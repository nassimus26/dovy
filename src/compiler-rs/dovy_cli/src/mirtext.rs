// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! MIR as text, whole: every field of a [`Program`], one line a thing,
//! for the compiler written in Dovy (`src/compiler/src/mir`) to read back,
//! print again and run its own passes on (`dovy mir-text`, the `selfhost`
//! test).
//!
//! A line is words separated by one space. Text (names, symbols, bytes)
//! is written in hexadecimal after an `x`, so no word holds a space, and
//! a float is its bits. `-` stands for nothing. The form is described
//! beside its reader, `src/compiler/src/mir/text.dovy`.

use std::fmt::Write;

use dovy_mir::{
    Abi, Base, Callee, Const, DbgTy, Function, GuardTest, Inline, Lane, LayoutField, MTy, Num, Operand, Place, Program,
    RefSlot, Rvalue, Stmt, TableEntry, Terminator,
};

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(1 + 2 * bytes.len());
    out.push('x');
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn text(s: &str) -> String {
    hex(s.as_bytes())
}

fn opt<T: ToString>(v: Option<T>) -> String {
    v.map_or_else(|| "-".to_string(), |v| v.to_string())
}

fn flag(b: bool) -> u8 {
    u8::from(b)
}

fn lane(l: Lane) -> &'static str {
    match l {
        Lane::I8 => "i8",
        Lane::I16 => "i16",
        Lane::I32 => "i32",
        Lane::I64 => "i64",
        Lane::F32 => "f32",
        Lane::F64 => "f64",
    }
}

fn mty(t: MTy) -> String {
    match t {
        MTy::I8 => "i8".into(),
        MTy::I16 => "i16".into(),
        MTy::I32 => "i32".into(),
        MTy::I64 => "i64".into(),
        MTy::F32 => "f32".into(),
        MTy::F64 => "f64".into(),
        MTy::Ptr => "ptr".into(),
        MTy::Agg(l) => format!("agg{}", l.0),
        MTy::Vec(l, n) => format!("vec{}x{n}", lane(l)),
    }
}

fn num(n: Num) -> String {
    match n {
        Num::Int { bits, signed: true } => format!("s{bits}"),
        Num::Int { bits, signed: false } => format!("u{bits}"),
        Num::Float { bits } => format!("f{bits}"),
        Num::Half { brain: false } => "half".into(),
        Num::Half { brain: true } => "bhalf".into(),
    }
}

fn dbg(t: DbgTy) -> String {
    match t {
        DbgTy::Bool => "bool".into(),
        DbgTy::Char => "char".into(),
        DbgTy::Int { bits, signed: true } => format!("s{bits}"),
        DbgTy::Int { bits, signed: false } => format!("u{bits}"),
        DbgTy::Float { bits } => format!("f{bits}"),
        DbgTy::String => "string".into(),
        DbgTy::Bytes => "bytes".into(),
        DbgTy::Value(l) => format!("value{}", l.0),
        DbgTy::Class(l) => format!("class{}", l.0),
        DbgTy::Tag(t) => format!("tag{t}"),
        DbgTy::List(l) => format!("list{l}"),
    }
}

fn place(p: Place) -> String {
    let (kind, l) = match p.base {
        Base::Local(l) => ('l', l.0),
        Base::Deref(l) => ('d', l.0),
    };
    format!("{kind}{l}.{}.{}", p.offset, mty(p.ty))
}

fn operand(o: &Operand) -> String {
    match o {
        Operand::Copy(p) => format!("={}", place(*p)),
        Operand::Addr(p) => format!("&{}", place(*p)),
        Operand::Const(Const::Int(v, t)) => format!("int.{v}.{}", mty(*t)),
        Operand::Const(Const::F32(v)) => format!("f32.{}", v.to_bits()),
        Operand::Const(Const::F64(v)) => format!("f64.{}", v.to_bits()),
        Operand::Const(Const::Data(d)) => format!("data.{}", d.0),
        Operand::Const(Const::DataAt(d, o)) => format!("dataat.{}.{o}", d.0),
        Operand::Const(Const::VTable(v)) => format!("vtable.{}", v.0),
        Operand::Const(Const::FuncAddr(f)) => format!("func.{}", f.0),
        Operand::Const(Const::ForeignAddr(f)) => format!("foreign.{}", f.0),
        Operand::Const(Const::TypeInfo(t)) => format!("typeinfo.{}", t.0),
        Operand::Const(Const::Global(g)) => format!("global.{g}"),
    }
}

/// A reference slot: its offset, its kind, how many guards, then four
/// words a guard (offset, type, `eq` or `nz`, the value compared).
fn slot(r: &RefSlot) -> String {
    let mut out = format!("{} {:?} {}", r.offset, r.kind, r.guards.len());
    for g in &r.guards {
        let (test, k) = match g.test {
            GuardTest::Eq(k) => ("eq", k),
            GuardTest::NonZero => ("nz", 0),
        };
        let _ = write!(out, " {} {} {test} {k}", g.offset, mty(g.ty));
    }
    out
}

fn field(out: &mut String, f: &LayoutField) {
    let _ = writeln!(out, "field {} {} {}", text(&f.name), f.offset, dbg(f.ty));
}

fn function(out: &mut String, f: &Function) {
    let abi = match f.abi {
        Abi::Dovy => "dovy",
        Abi::C => "c",
    };
    let inline = match f.inline {
        Inline::Default => "default",
        Inline::Always => "always",
        Inline::Lambda => "lambda",
        Inline::Never => "never",
        Inline::Cold => "cold",
    };
    let idiom = match f.idiom {
        None => "-",
        Some(dovy_mir::Idiom::DotAccumulate) => "dotaccumulate",
    };
    let _ = writeln!(
        out,
        "fn {} {} {abi} {inline} {} {} {idiom} {} {} {} {} {} {}",
        text(&f.name),
        text(&f.symbol),
        flag(f.optimize),
        flag(f.hot),
        f.ret.map_or_else(|| "-".into(), mty),
        opt(f.ret_local.map(|l| l.0)),
        opt(f.exn.map(|l| l.0)),
        f.loc.file,
        f.loc.line,
        f.loc.col,
    );
    let words = |it: Vec<String>| it.iter().fold(String::new(), |acc, w| acc + " " + w);
    let _ = writeln!(out, "params{}", words(f.params.iter().map(|p| p.0.to_string()).collect()));
    let _ = writeln!(out, "locals{}", words(f.locals.iter().map(|t| mty(*t)).collect()));
    for v in &f.vars {
        let _ = writeln!(out, "var {} {} {} {} {}", text(&v.name), v.local.0, dbg(v.ty), flag(v.param), flag(v.by_ref));
    }
    for r in &f.ret_refs {
        let _ = writeln!(out, "retref {}", slot(r));
    }
    for (l, k) in &f.local_refs {
        let _ = writeln!(out, "localref {} {k:?}", l.0);
    }
    for (l, slots) in &f.by_ref {
        let _ = writeln!(out, "byref {} {}", l.0, slots.len());
        for r in slots {
            let _ = writeln!(out, "byrefslot {} {}", l.0, slot(r));
        }
    }
    for l in &f.given {
        let _ = writeln!(out, "given {}", l.0);
    }
    for (l, fixed) in &f.fields {
        let _ = writeln!(out, "fields {} {}", l.0, flag(*fixed));
    }
    for (l, at) in &f.field_at {
        let _ = writeln!(out, "fieldat {} {at}", l.0);
    }
    for l in &f.list_blocks {
        let _ = writeln!(out, "listblock {}", l.0);
    }
    for l in &f.marks.peeked {
        let _ = writeln!(out, "peeked {}", l.0);
    }
    for (l, (lo, hi)) in &f.elem_ranges {
        let _ = writeln!(out, "elemrange {} {lo} {hi}", l.0);
    }
    for (l, key) in &f.vcalls {
        let _ = writeln!(out, "vcall {} {key}", l.0);
    }
    for b in &f.blocks {
        let _ = writeln!(
            out,
            "block {} {} {} {}",
            opt(b.unwind.map(|h| h.0)),
            b.term_loc.file,
            b.term_loc.line,
            b.term_loc.col
        );
        for s in &b.stmts {
            let _ = write!(out, "s {} {} {} {} ", opt(s.unwind.map(|h| h.0)), s.loc.file, s.loc.line, s.loc.col);
            match &s.kind {
                Stmt::Assign(dst, rv) => {
                    let _ = write!(out, "assign {} ", place(*dst));
                    let _ = match rv {
                        Rvalue::Use(a) => writeln!(out, "use {}", operand(a)),
                        Rvalue::Bin(op, n, a, b, site) => {
                            writeln!(out, "bin {op:?} {} {} {} {}", num(*n), operand(a), operand(b), site.0)
                        }
                        Rvalue::Un(op, n, a, site) => writeln!(out, "un {op:?} {} {} {}", num(*n), operand(a), site.0),
                        Rvalue::Offset(a, b, k) => writeln!(out, "offset {} {} {k}", operand(a), operand(b)),
                        Rvalue::Splat(a) => writeln!(out, "splat {}", operand(a)),
                        Rvalue::Fma(n, a, b, c) => {
                            writeln!(out, "fma {} {} {} {}", num(*n), operand(a), operand(b), operand(c))
                        }
                        Rvalue::Select(n, a, b, c) => {
                            writeln!(out, "select {} {} {} {}", num(*n), operand(a), operand(b), operand(c))
                        }
                        Rvalue::Cast { from, to, value, site } => {
                            writeln!(out, "cast {} {} {} {}", num(*from), num(*to), operand(value), site.0)
                        }
                    };
                }
                Stmt::Copy { dst, src } => {
                    let _ = writeln!(out, "copy {} {}", place(*dst), place(*src));
                }
                Stmt::Call { dest, callee, args } => {
                    let callee = match callee {
                        Callee::Func(f) => format!("func {}", f.0),
                        Callee::Runtime(rt) => format!("rt {}", rt.symbol()),
                        Callee::Indirect(p) => format!("ind {}", place(*p)),
                        Callee::IndirectC(p) => format!("indc {}", place(*p)),
                        Callee::Foreign(f) => format!("foreign {}", f.0),
                        Callee::ForeignPtr(f, p) => format!("foreignptr {} {}", f.0, place(*p)),
                    };
                    let _ = writeln!(
                        out,
                        "call {} {callee}{}",
                        dest.map_or_else(|| "-".into(), place),
                        words(args.iter().map(operand).collect())
                    );
                }
            }
        }
        let _ = match &b.term {
            Terminator::Goto(t) => writeln!(out, "term goto {}", t.0),
            Terminator::Branch { cond, then, els } => {
                writeln!(out, "term branch {} {} {}", operand(cond), then.0, els.0)
            }
            Terminator::Return => writeln!(out, "term return"),
            Terminator::Fail { message, site } => writeln!(out, "term fail {} {}", operand(message), site.0),
            Terminator::Trap { kind, site } => writeln!(out, "term trap {kind:?} {}", site.0),
            Terminator::Unreachable => writeln!(out, "term unreachable"),
        };
    }
    out.push_str("end\n");
}

/// The whole of `program` as text.
pub fn write(program: &Program) -> String {
    let mut out = String::from("mir 1\n");
    let _ = writeln!(out, "ptr {}", program.ptr_bytes);
    let _ = writeln!(out, "globals {}", program.globals);
    let _ = writeln!(out, "entry {}", opt(program.entry.map(|f| f.0)));
    for f in &program.files {
        let _ = writeln!(out, "file {} {}", text(&f.display), text(&f.path));
    }
    for d in &program.data {
        let _ = writeln!(out, "data {}", hex(d));
    }
    for l in &program.layouts {
        let _ = writeln!(out, "layout {} {} {} {}", text(&l.name), l.size, l.align, flag(l.class));
        for f in &l.fields {
            field(&mut out, f);
        }
        for (name, fields) in &l.variants {
            let _ = writeln!(out, "variant {}", text(name));
            for f in fields {
                field(&mut out, f);
            }
        }
        for r in &l.refs {
            let _ = writeln!(out, "ref {}", slot(r));
        }
    }
    for v in &program.vtables {
        let _ = write!(out, "vtable {} {} {}", v.type_id, v.obj_offset, v.dyn_key);
        for f in &v.funcs {
            let _ = write!(out, " {}", f.0);
        }
        out.push('\n');
    }
    for t in &program.type_infos {
        let _ = write!(
            out,
            "typeinfo {} {} {} {} {} {} {}",
            text(&t.name),
            opt(t.drop.map(|f| f.0)),
            opt(t.trace.map(|f| f.0)),
            flag(t.cyclic),
            flag(t.shallow),
            opt(t.close.map(|f| f.0)),
            opt(t.parent.map(|p| p.0)),
        );
        for m in &t.methods {
            let _ = match m {
                TableEntry::Func(f) => write!(out, " f{}", f.0),
                TableEntry::VTable(v) => write!(out, " v{}", v.0),
            };
        }
        out.push('\n');
    }
    for t in &program.tags {
        let _ = write!(out, "tag {} {} {}", text(&t.name), t.bytes, t.variants.len());
        for v in &t.variants {
            let _ = write!(out, " {}", text(v));
        }
        for v in &t.values {
            let _ = write!(out, " {v}");
        }
        out.push('\n');
    }
    for l in &program.lists {
        let _ = writeln!(out, "list {} {}", text(&l.name), l.elem.map_or_else(|| "-".into(), dbg));
    }
    let signed = |(t, s): (MTy, bool)| format!("{}:{}", mty(t), flag(s));
    for c in &program.foreigns {
        let _ =
            write!(out, "foreign {} {} {}", text(&c.symbol), opt(c.variadic), c.ret.map_or_else(|| "-".into(), signed));
        for p in &c.params {
            let _ = write!(out, " {}", signed(*p));
        }
        out.push('\n');
    }
    // The two maps in the order of their layouts, so the text is the same
    // from one run to the next.
    let mut structs: Vec<_> = program.c_structs.iter().collect();
    structs.sort_by_key(|(l, _)| l.0);
    for (l, fields) in structs {
        let _ = write!(out, "cstruct {}", l.0);
        for (off, t) in fields {
            let _ = write!(out, " {off} {}", mty(*t));
        }
        out.push('\n');
    }
    let mut enums: Vec<_> = program.c_enums.iter().collect();
    enums.sort_by_key(|(l, _)| l.0);
    for (l, (t, s)) in enums {
        let _ = writeln!(out, "cenum {} {} {}", l.0, mty(*t), flag(*s));
    }
    for e in &program.exports {
        let _ = writeln!(out, "export {} {}", e.func.0, opt(e.ret_signed.map(flag)));
    }
    for p in &program.prototypes {
        let _ = write!(out, "proto {}", text(&p.ret));
        for (name, ty) in &p.params {
            let _ = write!(out, " {} {}", text(name), text(ty));
        }
        out.push('\n');
    }
    for d in &program.c_struct_decls {
        let _ = write!(out, "cdecl {} {} {}", text(&d.name), d.file, d.fields.len());
        for (name, ty) in &d.fields {
            let _ = write!(out, " {} {}", text(name), text(ty));
        }
        match &d.values {
            None => out.push_str(" -"),
            Some((ty, values)) => {
                let _ = write!(out, " {}", text(ty));
                for (name, v) in values {
                    let _ = write!(out, " {} {v}", text(name));
                }
            }
        }
        out.push('\n');
    }
    for f in &program.functions {
        function(&mut out, f);
    }
    out
}
