// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The few `String` operations the prelude cannot write itself (chapters
//! 2.3 and 17.4): reading a byte, copying a range of bytes, searching, and
//! making a string from bytes. Everything else on strings is Dovy code in
//! the prelude over these.

use super::FnLower;
use crate::{Base, BinOp, Callee, MTy, Num, Operand, Place, RuntimeFn, Rvalue, Stmt, Terminator, TrapKind};

impl FnLower<'_, '_> {
    fn string_param(&self, i: usize) -> Place {
        let l = self.locals[self.body.params[i].0 as usize].expect("a parameter");
        Place::local(l, self.func.locals[l.0 as usize])
    }

    /// The bytes and the length of the string at `s`.
    pub(super) fn str_parts(&mut self, s: Place) -> (Operand, Operand) {
        let p = self.l.program.ptr_bytes;
        (self.str_data(s), Operand::Copy(s.field(p, MTy::I64)))
    }

    /// Where the bytes of the string at `s` are: its first word, when the
    /// low bit of its first byte is set, holds them itself after that
    /// byte (an inline string, chapter 2.3); otherwise it points to them.
    pub(super) fn str_data(&mut self, s: Place) -> Operand {
        let byte = Num::Int { bits: 8, signed: false };
        let site = self.l.program.add_data(Vec::new());
        let one = self.int(1, MTy::I8);
        let inline =
            self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, Operand::Copy(s.field(0, MTy::I8)), one, site));
        let out = self.temp(MTy::Ptr);
        let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: inline, then: yes, els: no }, yes);
        // The word is copied, so that the string itself never has its
        // address taken: its fields stay in registers.
        let wty = if self.l.program.ptr_bytes == 8 { MTy::I64 } else { MTy::I32 };
        let word = self.temp(wty);
        self.assign(word, Rvalue::Use(Operand::Copy(s.field(0, wty))));
        let one = self.int(1, MTy::I64);
        self.assign(out, Rvalue::Offset(Operand::Addr(word), one, 1));
        self.term_to(Terminator::Goto(join), no);
        self.assign(out, Rvalue::Use(Operand::Copy(s.field(0, MTy::Ptr))));
        self.term_to(Terminator::Goto(join), join);
        Operand::Copy(out)
    }

    pub(super) fn fail_unless(&mut self, ok: Operand, kind: TrapKind) {
        let (good, bad) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: good, els: bad }, bad);
        let site = self.site_here();
        self.term_to(Terminator::Trap { kind, site }, good);
    }

    /// `String.__byte`, `String.__slice`, `String.__find`, `__string` and
    /// `__parseFloat`.
    pub(super) fn text_intrinsic(&mut self, name: &str) {
        let site = self.l.program.add_data(Vec::new());
        let signed = Num::Int { bits: 64, signed: true };
        let unsigned = Num::Int { bits: 64, signed: false };
        let byte = Num::Int { bits: 8, signed: false };
        let ret = self.func.ret_local.map(|r| Place::local(r, self.func.locals[r.0 as usize]));
        match name {
            // `s.__byte(i)`: byte `i`, as an `Int`; fails outside the string.
            "String.__byte" => {
                let s = self.string_param(0);
                let index = Operand::Copy(self.string_param(1));
                let len = Operand::Copy(s.field(self.l.program.ptr_bytes, MTy::I64));
                let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, unsigned, index, len, site));
                self.fail_unless(ok, TrapKind::IndexOutOfRange);
                let ptr = self.str_data(s);
                let addr = self.compute(MTy::Ptr, Rvalue::Offset(ptr, index, 1));
                let l = self.ptr_local(addr);
                let b = Operand::Copy(Place { base: Base::Deref(l), offset: 0, ty: MTy::I8 });
                let v = self.compute(MTy::I64, Rvalue::Cast { from: byte, to: signed, value: b, site });
                self.assign(ret.expect("a result"), Rvalue::Use(v));
            }
            // `s.__slice(start, end)`: bytes `start..end`; fails unless
            // `0 <= start <= end <= byteCount`. The callers keep both on
            // character boundaries.
            "String.__slice" => {
                let s = self.string_param(0);
                let (start, end) = (Operand::Copy(self.string_param(1)), Operand::Copy(self.string_param(2)));
                let len = Operand::Copy(s.field(self.l.program.ptr_bytes, MTy::I64));
                let zero = self.int(0, MTy::I64);
                let a = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, start, zero, site));
                let b = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, signed, start, end, site));
                let c = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, signed, end, len, site));
                let ab = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, a, b, site));
                let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ab, c, site));
                self.fail_unless(ok, TrapKind::IndexOutOfRange);
                let out = ret.expect("a result");
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::StrSlice),
                    args: vec![Operand::Addr(out), Operand::Addr(s), start, end],
                });
            }
            "String.__find" => {
                let (s, needle) = (self.string_param(0), self.string_param(1));
                let from = Operand::Copy(self.string_param(2));
                self.push(Stmt::Call {
                    dest: Some(ret.expect("a result")),
                    callee: Callee::Runtime(RuntimeFn::StrFind),
                    args: vec![Operand::Addr(s), Operand::Addr(needle), from],
                });
            }
            "String.__count" => {
                let (s, needle) = (self.string_param(0), self.string_param(1));
                self.push(Stmt::Call {
                    dest: Some(ret.expect("a result")),
                    callee: Callee::Runtime(RuntimeFn::StrCuts),
                    args: vec![Operand::Addr(s), Operand::Addr(needle)],
                });
            }
            "String.__hasAt" => {
                let (s, part) = (self.string_param(0), self.string_param(1));
                let at = Operand::Copy(self.string_param(2));
                self.push(Stmt::Call {
                    dest: Some(ret.expect("a result")),
                    callee: Callee::Runtime(RuntimeFn::StrHasAt),
                    args: vec![Operand::Addr(s), Operand::Addr(part), at],
                });
            }
            "String.__asciiState" => {
                let s = self.string_param(0);
                let which = Operand::Copy(self.string_param(1));
                self.push(Stmt::Call {
                    dest: Some(ret.expect("a result")),
                    callee: Callee::Runtime(RuntimeFn::StrAsciiState),
                    args: vec![Operand::Addr(s), which],
                });
            }
            "String.__asciiCased" => {
                let s = self.string_param(0);
                let which = Operand::Copy(self.string_param(1));
                let out = ret.expect("a result");
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::StrAsciiCase),
                    args: vec![Operand::Addr(out), Operand::Addr(s), which],
                });
            }
            "__parseFloat" => {
                let s = self.string_param(0);
                self.push(Stmt::Call {
                    dest: Some(ret.expect("a result")),
                    callee: Callee::Runtime(RuntimeFn::StrToFloat),
                    args: vec![Operand::Addr(s)],
                });
            }
            // `__string(bytes)`: a string of the bytes of a `List<u8>`.
            "__string" => {
                let list = Operand::Copy(self.string_param(0));
                let n = self.list_len(list);
                let u8_ty = dovy_hir::Ty::Int(dovy_hir::IntTy::U8);
                let zero = self.int(0, MTy::I64);
                let first = self.elem_place(list, zero, u8_ty).expect("bytes take space");
                let out = ret.expect("a result");
                self.push(Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::StrFromBytes),
                    args: vec![Operand::Addr(out), Operand::Addr(first), n],
                });
            }
            other => panic!("no intrinsic `{other}` on `String`"),
        }
        self.term(Terminator::Return);
    }
}
