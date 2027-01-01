// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The first piece of the in-process engine of `src/std/script` (chapter
//! 31.10, stage 2): the functions of a checked script whose MIR holds only
//! integer, `Bool` and `f64` scalars (arithmetic, comparisons, conversions
//! between `Int` and `f64`, branches, calls of other such functions) become a flat register code that the host runs in
//! its own process (`src/std/script/fast.dovy`), with no round trip to the
//! worker. Everything else stays with the worker's interpreter.
//!
//! A function's code is a list of integers. Every operand is a register:
//! the function's locals come first, then one register per constant, set
//! from `init` when a call starts. Instructions (`line` is the source line
//! a failure names):
//!
//! - `MOV d a`
//! - `ADD..GE d a b line`, the arithmetic and comparisons of `Int` (64-bit,
//!   failing on overflow and division by zero, as the reference
//!   interpreter does), and `AND`, `OR`, `XOR` on `Int` and `Bool`
//! - `NEG d a line`
//! - `FADD..FGE d a b line`, the arithmetic and comparisons of `f64` (IEEE
//!   754, which cannot fail), a register holding the number's bits
//! - `FNEG d a line`, `ITOF d a line`, and `FTOI d a line`, which fails
//!   when the number has a fraction or does not fit an `Int`
//! - `JMP t`, `BR c t e` (to `t` when `c` is not zero), `RET`
//! - `CALL f d n a1..an line`, `d` being -1 for no result
//! - `TRAP kind line`, a failed check of the source

use std::collections::HashMap;

use dovy_mir::{
    BinOp, Callee, Const, Function, MTy, Num, Operand, Place, Program, Rvalue, Stmt, Terminator, TrapKind, UnOp,
};
use serde_json::{Value, json};

const MOV: i64 = 0;
const ADD: i64 = 1;
const SUB: i64 = 2;
const MUL: i64 = 3;
const DIV: i64 = 4;
const REM: i64 = 5;
const AND: i64 = 6;
const OR: i64 = 7;
const XOR: i64 = 8;
const EQ: i64 = 11;
const NE: i64 = 12;
const LT: i64 = 13;
const LE: i64 = 14;
const GT: i64 = 15;
const GE: i64 = 16;
const NEG: i64 = 17;
const JMP: i64 = 19;
const BR: i64 = 20;
const RET: i64 = 21;
const CALL: i64 = 22;
const TRAP: i64 = 23;
const FADD: i64 = 24;
const FSUB: i64 = 25;
const FMUL: i64 = 26;
const FDIV: i64 = 27;
const FREM: i64 = 28;
const FEQ: i64 = 29;
const FNE: i64 = 30;
const FLT: i64 = 31;
const FLE: i64 = 32;
const FGT: i64 = 33;
const FGE: i64 = 34;
const FNEG: i64 = 35;
const ITOF: i64 = 36;
const FTOI: i64 = 37;

/// The trap kinds the host names: the reference interpreter's messages.
fn trap_code(k: TrapKind) -> i64 {
    k as i64
}

struct Code {
    code: Vec<i64>,
    /// Registers past the locals, each set to its constant.
    consts: Vec<i64>,
    nlocals: usize,
    params: Vec<i64>,
    ret: i64,
    /// The functions it calls, by MIR index.
    calls: Vec<u32>,
}

fn is_int(t: MTy) -> bool {
    matches!(t, MTy::I8 | MTy::I16 | MTy::I32 | MTy::I64)
}

/// What a register holds: an integer, or the bits of an `f64`.
fn is_scalar(t: MTy) -> bool {
    is_int(t) || t == MTy::F64
}

impl Code {
    fn reg(&mut self, p: &Place) -> Option<i64> {
        match p.base {
            dovy_mir::Base::Local(l) if p.offset == 0 && is_scalar(p.ty) => Some(l.0 as i64),
            _ => None,
        }
    }

    fn operand(&mut self, o: &Operand) -> Option<i64> {
        match o {
            Operand::Copy(p) => self.reg(p),
            Operand::Const(Const::Int(v, t)) if is_int(*t) => Some(self.constant(*v)),
            Operand::Const(Const::F64(x)) => Some(self.constant(x.to_bits() as i64)),
            _ => None,
        }
    }

    /// The register that holds the constant `v`.
    fn constant(&mut self, v: i64) -> i64 {
        let at = match self.consts.iter().position(|c| *c == v) {
            Some(i) => i,
            None => {
                self.consts.push(v);
                self.consts.len() - 1
            }
        };
        (self.nlocals + at) as i64
    }
}

/// The code of `f`, or None when it holds anything the host's interpreter
/// does not run.
fn translate(f: &Function, program: &Program) -> Option<Code> {
    if f.locals.iter().any(|t| !is_scalar(*t)) || f.ret.is_some_and(|t| !is_scalar(t)) {
        return None;
    }
    let mut c = Code {
        code: Vec::new(),
        consts: Vec::new(),
        nlocals: f.locals.len(),
        params: f.params.iter().map(|l| l.0 as i64).collect(),
        ret: f.ret_local.map_or(-1, |l| l.0 as i64),
        calls: Vec::new(),
    };
    // Each block's start, and the jumps to patch once all are known.
    let mut starts: Vec<i64> = Vec::new();
    let mut patches: Vec<(usize, u32)> = Vec::new();
    for b in &f.blocks {
        starts.push(c.code.len() as i64);
        for s in &b.stmts {
            let line = i64::from(s.loc.line);
            match &s.kind {
                Stmt::Assign(dst, rv) => {
                    let d = c.reg(dst)?;
                    match rv {
                        Rvalue::Use(a) => {
                            let a = c.operand(a)?;
                            c.code.extend([MOV, d, a]);
                        }
                        Rvalue::Bin(op, Num::Int { bits, signed }, a, b, _) => {
                            let wide = *bits == 64 && *signed;
                            let small = *signed || *bits == 8;
                            let code = match op {
                                BinOp::Add if wide => ADD,
                                BinOp::Sub if wide => SUB,
                                BinOp::Mul if wide => MUL,
                                BinOp::Div if wide => DIV,
                                BinOp::Rem if wide => REM,
                                BinOp::And if small => AND,
                                BinOp::Or if small => OR,
                                BinOp::Xor if small => XOR,
                                BinOp::Eq if small => EQ,
                                BinOp::Ne if small => NE,
                                BinOp::Lt if small => LT,
                                BinOp::Le if small => LE,
                                BinOp::Gt if small => GT,
                                BinOp::Ge if small => GE,
                                _ => return None,
                            };
                            let (a, b) = (c.operand(a)?, c.operand(b)?);
                            c.code.extend([code, d, a, b, line]);
                        }
                        Rvalue::Un(UnOp::Neg, Num::Int { bits: 64, signed: true }, a, _) => {
                            let a = c.operand(a)?;
                            c.code.extend([NEG, d, a, line]);
                        }
                        Rvalue::Bin(op, Num::Float { bits: 64 }, a, b, _) => {
                            let code = match op {
                                BinOp::Add => FADD,
                                BinOp::Sub => FSUB,
                                BinOp::Mul => FMUL,
                                BinOp::Div => FDIV,
                                BinOp::Rem => FREM,
                                BinOp::Eq => FEQ,
                                BinOp::Ne => FNE,
                                BinOp::Lt => FLT,
                                BinOp::Le => FLE,
                                BinOp::Gt => FGT,
                                BinOp::Ge => FGE,
                                _ => return None,
                            };
                            let (a, b) = (c.operand(a)?, c.operand(b)?);
                            c.code.extend([code, d, a, b, line]);
                        }
                        Rvalue::Un(UnOp::Neg, Num::Float { bits: 64 }, a, _) => {
                            let a = c.operand(a)?;
                            c.code.extend([FNEG, d, a, line]);
                        }
                        Rvalue::Cast {
                            from: Num::Int { bits: 64, signed: true },
                            to: Num::Float { bits: 64 },
                            value,
                            ..
                        } => {
                            let a = c.operand(value)?;
                            c.code.extend([ITOF, d, a, line]);
                        }
                        Rvalue::Cast {
                            from: Num::Float { bits: 64 },
                            to: Num::Int { bits: 64, signed: true },
                            value,
                            ..
                        } => {
                            let a = c.operand(value)?;
                            c.code.extend([FTOI, d, a, line]);
                        }
                        _ => return None,
                    }
                }
                Stmt::Call { dest, callee: Callee::Func(id), args } => {
                    let callee = program.functions.get(id.0 as usize)?;
                    if callee.params.len() != args.len() {
                        return None;
                    }
                    let d = match dest {
                        Some(p) => c.reg(p)?,
                        None => -1,
                    };
                    let mut ops = vec![CALL, i64::from(id.0), d, args.len() as i64];
                    for a in args {
                        ops.push(c.operand(a)?);
                    }
                    ops.push(line);
                    c.code.extend(ops);
                    c.calls.push(id.0);
                }
                _ => return None,
            }
        }
        let line = i64::from(b.term_loc.line);
        match &b.term {
            Terminator::Goto(t) => {
                c.code.extend([JMP, 0]);
                patches.push((c.code.len() - 1, t.0));
            }
            Terminator::Branch { cond, then, els } => {
                let r = c.operand(cond)?;
                c.code.extend([BR, r, 0, 0]);
                patches.push((c.code.len() - 2, then.0));
                patches.push((c.code.len() - 1, els.0));
            }
            Terminator::Return => c.code.push(RET),
            Terminator::Trap { kind, .. } => c.code.extend([TRAP, trap_code(*kind), line]),
            Terminator::Unreachable => c.code.extend([TRAP, 0, line]),
            Terminator::Fail { .. } => return None,
        }
    }
    for (at, block) in patches {
        c.code[at] = *starts.get(block as usize)?;
    }
    Some(c)
}

/// The in-process code of the functions `entries` names (name, then the
/// MIR function's index), and of every function they call: `{"functions":
/// [...], "entries": {name: index}}`, holding only the entries whose whole
/// call graph translates. Null when none does.
pub fn fast_code(program: &Program, entries: &[(String, u32)]) -> Value {
    let mut codes: HashMap<u32, Option<Code>> = HashMap::new();
    let mut order: Vec<u32> = Vec::new();
    let mut good: Vec<(String, u32)> = Vec::new();
    'entries: for (name, root) in entries {
        // Every function it reaches, translated once.
        let mut todo = vec![*root];
        let mut seen: Vec<u32> = Vec::new();
        while let Some(id) = todo.pop() {
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let code = codes
                .entry(id)
                .or_insert_with(|| program.functions.get(id as usize).and_then(|f| translate(f, program)));
            let Some(code) = code else { continue 'entries };
            todo.extend(code.calls.iter().copied());
        }
        for id in seen {
            if !order.contains(&id) {
                order.push(id);
            }
        }
        good.push((name.clone(), *root));
    }
    if good.is_empty() {
        return Value::Null;
    }
    // Calls name functions by their place in this list.
    let index: HashMap<u32, usize> = order.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let functions: Vec<Value> = order
        .iter()
        .map(|id| {
            let c = codes[id].as_ref().expect("translated");
            let mut code = c.code.clone();
            let mut pc = 0;
            while pc < code.len() {
                let op = code[pc];
                let width = match op {
                    MOV => 3,
                    ADD..=GE | FADD..=FGE => 5,
                    NEG | FNEG..=FTOI => 4,
                    JMP => 2,
                    BR => 4,
                    RET => 1,
                    CALL => 5 + code[pc + 3] as usize,
                    _ => 3,
                };
                if op == CALL {
                    code[pc + 1] = index[&(code[pc + 1] as u32)] as i64;
                }
                pc += width;
            }
            let f = &program.functions[*id as usize];
            let mut init = vec![0i64; c.nlocals];
            init.extend(&c.consts);
            json!({"name": f.name, "params": c.params, "ret": c.ret, "locals": c.nlocals, "init": init, "code": code})
        })
        .collect();
    let entries: serde_json::Map<String, Value> = good.iter().map(|(n, id)| (n.clone(), json!(index[id]))).collect();
    json!({"functions": functions, "entries": entries})
}
