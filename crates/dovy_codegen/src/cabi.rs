// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! How the platform's C convention passes a `@Layout(C)` value, which C
//! takes and gives by value (chapters 15.2 and 25.8). Every backend passes
//! scalars; this module says which scalars a struct becomes, from the
//! offsets and types of its fields, so that the backends agree:
//!
//! - x86-64 System V (Linux, macOS on Intel): up to 16 bytes in one or two
//!   registers, each eight bytes in a general or a vector register as its
//!   fields say; larger or misaligned structs are copied onto the stack, and
//!   so is a struct whose registers are no longer free. Larger results are
//!   written where a hidden pointer says.
//! - AArch64 (AAPCS64, Apple's variant): up to four floats of one type (a
//!   homogeneous aggregate) in vector registers; other structs up to 16
//!   bytes in one or two general registers; larger ones by a pointer to a
//!   copy. A struct that no longer fits in registers goes on the stack and
//!   leaves the rest of its registers unused.
//! - WebAssembly: a struct of one scalar as that scalar; any other by a
//!   pointer to a copy.
//! - x86-64 Windows: a struct of 1, 2, 4 or 8 bytes as an integer; any
//!   other by a pointer to a copy.

use dovy_mir::{MTy, Program};

/// A scalar of a plan: `I8` to `I64`, `F32` or `F64`.
pub type Type = MTy;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    SysV64,
    Win64,
    Aapcs64 {
        apple: bool,
    },
    /// WebAssembly's "basic C ABI".
    Wasm32,
}

/// How one parameter is passed.
#[derive(Debug, Clone, PartialEq)]
pub enum Pass {
    /// A scalar, as itself.
    Scalar,
    /// A struct as scalars: each read from its offset as its type. The
    /// `skip` values come first, unused: they take the registers C leaves
    /// free when the struct goes on the stack.
    Parts { skip: Vec<Type>, parts: Vec<(u32, Type)> },
    /// x86-64: copied onto the stack, in this many bytes.
    Stack(u32),
    /// A pointer to a copy that the caller makes.
    Ref,
    /// A `@Layout(C)` enum: its tag, an integer of this type, extended as
    /// signed or not.
    Enum(Type, bool),
}

/// How the result comes back.
#[derive(Debug, Clone, PartialEq)]
pub enum Ret {
    None,
    Scalar,
    Parts(Vec<(u32, Type)>),
    /// Written where a hidden first parameter points.
    Sret,
    /// A `@Layout(C)` enum's tag.
    Enum(Type, bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub params: Vec<Pass>,
    pub ret: Ret,
}

impl Plan {
    /// Whether any value is a struct: otherwise every value is a scalar.
    pub fn has_structs(&self) -> bool {
        self.ret != Ret::None && self.ret != Ret::Scalar || self.params.iter().any(|p| *p != Pass::Scalar)
    }
}

fn cl(t: MTy) -> Type {
    match t {
        MTy::Ptr | MTy::Agg(_) => MTy::I64,
        t => t,
    }
}

fn is_float(t: MTy) -> bool {
    matches!(t, MTy::F32 | MTy::F64)
}

/// A struct as the classifier sees it.
struct Shape<'a> {
    size: u32,
    leaves: &'a [(u32, MTy)],
}

fn shape(program: &Program, t: MTy) -> Option<Shape<'_>> {
    let MTy::Agg(l) = t else { return None };
    let layout = program.layout(l);
    let leaves = program.c_structs.get(&l).map_or(&[][..], Vec::as_slice);
    Some(Shape { size: layout.size, leaves })
}

/// The plan of a C signature on `arch`. Fails only for a case this
/// backend does not pass yet.
pub fn plan(arch: Arch, program: &Program, params: &[MTy], ret: Option<MTy>) -> Result<Plan, String> {
    // A C enum is passed as its integer: classify that, then say so.
    let as_int = |t: MTy| match t {
        MTy::Agg(l) => program.c_enums.get(&l).map_or(t, |(m, _)| *m),
        t => t,
    };
    let enum_of = |t: MTy| match t {
        MTy::Agg(l) => program.c_enums.get(&l).map(|(m, signed)| (cl(*m), *signed)),
        _ => None,
    };
    let ints: Vec<MTy> = params.iter().map(|t| as_int(*t)).collect();
    let mut plan = match arch {
        Arch::SysV64 => sysv(program, &ints, ret.map(as_int)),
        Arch::Win64 => win64(program, &ints, ret.map(as_int)),
        Arch::Wasm32 => wasm(program, &ints, ret.map(as_int)),
        Arch::Aapcs64 { apple } => aapcs(program, &ints, ret.map(as_int), apple)?,
    };
    for (pass, t) in plan.params.iter_mut().zip(params) {
        if let Some((ty, signed)) = enum_of(*t) {
            *pass = Pass::Enum(ty, signed);
        }
    }
    if let Some((ty, signed)) = ret.and_then(enum_of) {
        plan.ret = Ret::Enum(ty, signed);
    }
    Ok(plan)
}

// --------------------------------------------------------- WebAssembly

fn wasm(program: &Program, params: &[MTy], ret: Option<MTy>) -> Plan {
    let one = |s: &Shape<'_>| match s.leaves {
        [(off, t)] if s.size == size(*t) => Some(vec![(*off, *t)]),
        _ => None,
    };
    let params = params
        .iter()
        .map(|t| match shape(program, *t) {
            None => Pass::Scalar,
            Some(s) => one(&s).map_or(Pass::Ref, |parts| Pass::Parts { skip: Vec::new(), parts }),
        })
        .collect();
    let ret = match ret {
        None => Ret::None,
        Some(t) => match shape(program, t) {
            None => Ret::Scalar,
            Some(s) => one(&s).map_or(Ret::Sret, Ret::Parts),
        },
    };
    Plan { params, ret }
}

// ------------------------------------------------------------ System V

/// The eightbytes of a struct of at most 16 bytes whose fields are all
/// aligned: each a general (I64) or a vector (F32, F64) register.
fn sysv_parts(s: &Shape<'_>) -> Option<Vec<(u32, Type)>> {
    if s.size > 16 || s.leaves.iter().any(|(off, t)| off % size(*t) != 0) {
        return None;
    }
    let mut parts = Vec::new();
    for k in 0..s.size.div_ceil(8) {
        let lo = k * 8;
        let inside: Vec<&(u32, MTy)> = s.leaves.iter().filter(|(off, _)| *off >= lo && *off < lo + 8).collect();
        if inside.is_empty() {
            continue;
        }
        let ty = if inside.iter().all(|(_, t)| is_float(*t)) {
            let end = inside.iter().map(|(off, t)| off + size(*t)).max().unwrap_or(lo);
            if end - lo <= 4 { MTy::F32 } else { MTy::F64 }
        } else {
            MTy::I64
        };
        parts.push((lo, ty));
    }
    Some(parts)
}

fn size(t: MTy) -> u32 {
    match t {
        MTy::I8 => 1,
        MTy::I16 => 2,
        MTy::I32 | MTy::F32 => 4,
        _ => 8,
    }
}

fn sysv(program: &Program, params: &[MTy], ret: Option<MTy>) -> Plan {
    let (mut ints, mut sses) = (6u32, 8u32);
    let ret = match ret {
        None => Ret::None,
        Some(t) => match shape(program, t) {
            None => Ret::Scalar,
            Some(s) => match sysv_parts(&s) {
                Some(parts) => Ret::Parts(parts),
                None => {
                    ints -= 1;
                    Ret::Sret
                }
            },
        },
    };
    let mut out = Vec::new();
    for t in params {
        let Some(s) = shape(program, *t) else {
            let n = if is_float(*t) { &mut sses } else { &mut ints };
            *n = n.saturating_sub(1);
            out.push(Pass::Scalar);
            continue;
        };
        let stack = Pass::Stack(s.size.next_multiple_of(8));
        let Some(parts) = sysv_parts(&s) else {
            out.push(stack);
            continue;
        };
        let need_sse = parts.iter().filter(|(_, t)| is_float(*t)).count() as u32;
        let need_int = parts.len() as u32 - need_sse;
        if need_int <= ints && need_sse <= sses {
            ints -= need_int;
            sses -= need_sse;
            out.push(Pass::Parts { skip: Vec::new(), parts });
        } else {
            out.push(stack);
        }
    }
    Plan { params: out, ret }
}

// ------------------------------------------------------------- Windows

fn win64_int(s: &Shape<'_>) -> Option<Type> {
    match s.size {
        1 => Some(MTy::I8),
        2 => Some(MTy::I16),
        4 => Some(MTy::I32),
        8 => Some(MTy::I64),
        _ => None,
    }
}

fn win64(program: &Program, params: &[MTy], ret: Option<MTy>) -> Plan {
    let ret = match ret {
        None => Ret::None,
        Some(t) => match shape(program, t) {
            None => Ret::Scalar,
            Some(s) => match win64_int(&s) {
                Some(ty) => Ret::Parts(vec![(0, ty)]),
                None => Ret::Sret,
            },
        },
    };
    let params = params
        .iter()
        .map(|t| match shape(program, *t) {
            None => Pass::Scalar,
            Some(s) => match win64_int(&s) {
                Some(ty) => Pass::Parts { skip: Vec::new(), parts: vec![(0, ty)] },
                None => Pass::Ref,
            },
        })
        .collect();
    Plan { params, ret }
}

// ------------------------------------------------------------- AArch64

/// A homogeneous floating-point aggregate: one to four floats of one type,
/// one after the other.
fn hfa(s: &Shape<'_>) -> Option<(Type, u32)> {
    let (_, first) = *s.leaves.first()?;
    if !is_float(first) || s.leaves.len() > 4 {
        return None;
    }
    let w = size(first);
    let same = s.leaves.iter().enumerate().all(|(i, (off, t))| *t == first && *off == i as u32 * w);
    (same && s.size == w * s.leaves.len() as u32).then_some((cl(first), s.leaves.len() as u32))
}

fn aapcs(program: &Program, params: &[MTy], ret: Option<MTy>, apple: bool) -> Result<Plan, String> {
    let ret = match ret {
        None => Ret::None,
        Some(t) => match shape(program, t) {
            None => Ret::Scalar,
            Some(s) => match hfa(&s) {
                Some((ty, n)) => Ret::Parts((0..n).map(|i| (i * size(ty), ty)).collect()),
                None if s.size <= 16 => Ret::Parts((0..s.size.div_ceil(8)).map(|i| (i * 8, MTy::I64)).collect()),
                None => Ret::Sret,
            },
        },
    };
    // The next general and vector registers.
    let (mut x, mut v) = (0u32, 0u32);
    let mut out = Vec::new();
    for t in params {
        let Some(s) = shape(program, *t) else {
            if is_float(*t) {
                v += 1;
            } else {
                x += 1;
            }
            out.push(Pass::Scalar);
            continue;
        };
        if let Some((ty, n)) = hfa(&s) {
            let parts: Vec<(u32, Type)> = (0..n).map(|i| (i * size(ty), ty)).collect();
            if v + n <= 8 {
                v += n;
                out.push(Pass::Parts { skip: Vec::new(), parts });
            } else if ty == MTy::F64 || apple {
                // On the stack, and no vector register is used after it.
                let skip = vec![MTy::F64; 8u32.saturating_sub(v) as usize];
                v = 8;
                out.push(Pass::Parts { skip, parts });
            } else {
                return Err("a C struct of `f32` fields passed after eight floating-point arguments is not compiled yet on Linux on Arm".into());
            }
            continue;
        }
        if s.size > 16 {
            x += 1;
            out.push(Pass::Ref);
            continue;
        }
        let n = s.size.div_ceil(8);
        let parts: Vec<(u32, Type)> = (0..n).map(|i| (i * 8, MTy::I64)).collect();
        // A struct starts at an even register only when a field is
        // naturally aligned to 16, which no field of a C struct here is:
        // `@Align`, like C's `aligned` attribute, does not count.
        let mut skip = Vec::new();
        if x + n <= 8 {
            x += n;
        } else {
            skip.extend(std::iter::repeat_n(MTy::I64, 8u32.saturating_sub(x) as usize));
            x = 8;
        }
        out.push(Pass::Parts { skip, parts });
    }
    Ok(Plan { params: out, ret })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dovy_mir::{Layout, LayoutId};

    fn program(structs: &[(u32, u32, Vec<(u32, MTy)>)]) -> Program {
        let mut p = Program::new(8);
        for (size, align, leaves) in structs {
            p.layouts.push(Layout {
                size: *size,
                align: *align,
                name: String::new(),
                class: false,
                fields: Vec::new(),
                variants: Vec::new(),
                refs: Vec::new(),
            });
            let id = LayoutId(p.layouts.len() as u32 - 1);
            p.c_structs.insert(id, leaves.clone());
        }
        p
    }

    fn agg(p: &Program, i: usize) -> MTy {
        MTy::Agg(LayoutId((p.layouts.len() - p.c_structs.len() + i) as u32))
    }

    #[test]
    fn sysv_classifies_eightbytes() {
        let p = program(&[
            (16, 8, vec![(0, MTy::F64), (8, MTy::I32)]),
            (8, 4, vec![(0, MTy::F32), (4, MTy::F32)]),
            (24, 8, vec![(0, MTy::I64), (8, MTy::I64), (16, MTy::I64)]),
            (12, 4, vec![(0, MTy::F32), (4, MTy::F32), (8, MTy::F32)]),
        ]);
        let made = super::plan(Arch::SysV64, &p, &[agg(&p, 0), agg(&p, 1), agg(&p, 2)], Some(agg(&p, 3))).unwrap();
        assert_eq!(made.params[0], Pass::Parts { skip: vec![], parts: vec![(0, MTy::F64), (8, MTy::I64)] });
        assert_eq!(made.params[1], Pass::Parts { skip: vec![], parts: vec![(0, MTy::F64)] });
        assert_eq!(made.params[2], Pass::Stack(24));
        assert_eq!(made.ret, Ret::Parts(vec![(0, MTy::F64), (8, MTy::F32)]));
    }

    #[test]
    fn sysv_spills_whole_structs() {
        let p = program(&[(16, 8, vec![(0, MTy::I64), (8, MTy::I64)])]);
        let five = vec![MTy::I64; 5];
        let made = super::plan(Arch::SysV64, &p, &[five, vec![agg(&p, 0)]].concat(), None).unwrap();
        assert_eq!(made.params[5], Pass::Stack(16));
    }

    #[test]
    fn aapcs_hfas_and_spills() {
        let p = program(&[
            (16, 4, vec![(0, MTy::F32), (4, MTy::F32), (8, MTy::F32), (12, MTy::F32)]),
            (12, 4, vec![(0, MTy::I32), (4, MTy::I32), (8, MTy::I32)]),
            (32, 8, vec![(0, MTy::I64), (8, MTy::I64), (16, MTy::I64), (24, MTy::I64)]),
        ]);
        let made =
            super::plan(Arch::Aapcs64 { apple: true }, &p, &[agg(&p, 0), agg(&p, 1), agg(&p, 2)], Some(agg(&p, 2)))
                .unwrap();
        assert_eq!(made.params[0], Pass::Parts { skip: vec![], parts: (0..4).map(|i| (i * 4, MTy::F32)).collect() });
        assert_eq!(made.params[1], Pass::Parts { skip: vec![], parts: vec![(0, MTy::I64), (8, MTy::I64)] });
        assert_eq!(made.params[2], Pass::Ref);
        assert_eq!(made.ret, Ret::Sret);
        let seven = vec![MTy::I64; 7];
        let made = super::plan(Arch::Aapcs64 { apple: false }, &p, &[seven, vec![agg(&p, 1)]].concat(), None).unwrap();
        assert_eq!(made.params[7], Pass::Parts { skip: vec![MTy::I64], parts: vec![(0, MTy::I64), (8, MTy::I64)] });
    }

    #[test]
    fn win64_passes_small_structs_as_integers() {
        let p = program(&[(8, 4, vec![(0, MTy::I32), (4, MTy::I32)]), (12, 4, vec![])]);
        let made = super::plan(Arch::Win64, &p, &[agg(&p, 0), agg(&p, 1)], Some(agg(&p, 1))).unwrap();
        assert_eq!(made.params[0], Pass::Parts { skip: vec![], parts: vec![(0, MTy::I64)] });
        assert_eq!(made.params[1], Pass::Ref);
        assert_eq!(made.ret, Ret::Sret);
    }
}
