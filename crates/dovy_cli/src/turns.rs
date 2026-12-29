// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Tasks that take turns under WASI (chapter 23.5). WebAssembly has no way
//! to leave a call and come back to it, and no host offers one to a program
//! outside a page. So the linked program is rewritten here, when it starts
//! tasks: a function that may wait can also be left in the middle, and
//! entered again there.
//!
//! A number, the *state*, says what goes on: 0, the program runs; 1, a
//! fiber leaves; 2, one comes back. The runtime's `dovy_wasi_leave` is where
//! a fiber parks: it sets the state to 1 and returns. Each function up the
//! stack looks at the state after a call that may wait, writes its locals
//! and which call it was to the fiber's own memory, and returns, down to the
//! runtime's loop (`dovy_wasi_resume`), which runs another fiber. To go on
//! with the first one, the loop sets the state to 2 and calls the fiber's
//! first function again: each function takes back its locals, jumps to the
//! call it was in and makes it again, until `dovy_wasi_leave` sets the state
//! to 0 and returns once more.
//!
//! In a large function each call writes only the locals that are needed after
//! it (`MANY`).
//!
//! A program that never waits pays for one comparison at the start of a
//! function that may, and one after each call in it.
//!
//! A task's stack is a block of the program's memory, with nothing under it
//! that stops a call that goes too deep. So a function that takes room on
//! it first looks whether there is any (`dovy_wasi_overflow`).
//!
//! `compiler/src/driver/turns.dovy` does the same.

use std::collections::{BTreeMap, BTreeSet};

/// The runtime's functions whose bodies are written here.
const LEAVE: &str = "dovy_wasi_leave";
const RESUME: &str = "dovy_wasi_resume";
/// What C has run as the program ends, inside of which nothing waits.
const AT_END: &str = "dovy_wasi_end";
/// Ends the program: the stack is used up.
const OVERFLOW: &str = "dovy_wasi_overflow";
/// The most that a fiber's stack has: what `main` has (`web.rs`).
const STACK_SIZE: i32 = 8 << 20;
const HELPERS: [&str; 5] = [LEAVE, "dovy_wasi_turns", "dovy_wasi_state", "dovy_wasi_frames", "dovy_wasi_stack"];
/// What the linker is asked to export for it, which goes again.
pub const EXPORTS: [&str; 9] = [
    LEAVE,
    RESUME,
    AT_END,
    OVERFLOW,
    "dovy_wasi_turns",
    "dovy_wasi_state",
    "dovy_wasi_frames",
    "dovy_wasi_stack",
    "__stack_pointer",
];

const I32: u8 = 0x7f;
const I64: u8 = 0x7e;
const F32: u8 = 0x7d;
const F64: u8 = 0x7c;
const V128: u8 = 0x7b;
const FUNCREF: u8 = 0x70;

type Answer<T> = Result<T, String>;

fn wrong<T>(what: &str) -> Answer<T> {
    Err(format!("the linked program has {what}, which `dovy` cannot rewrite for tasks that wait"))
}

/// Reads a module's bytes.
#[derive(Clone)]
struct Bytes<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Bytes<'a> {
    fn byte(&mut self) -> Answer<u8> {
        let Some(&c) = self.b.get(self.at) else { return wrong("an end in the middle") };
        self.at += 1;
        Ok(c)
    }
    fn number(&mut self) -> Answer<u32> {
        let (mut v, mut shift) = (0u64, 0);
        loop {
            let c = self.byte()?;
            v |= u64::from(c & 127) << shift;
            shift += 7;
            if c & 128 == 0 {
                return Ok(v as u32);
            }
        }
    }
    fn signed(&mut self) -> Answer<i64> {
        let (mut v, mut shift) = (0i64, 0);
        loop {
            let c = self.byte()?;
            v |= i64::from(c & 127) << shift;
            shift += 7;
            if c & 128 == 0 {
                return Ok(if shift < 64 && c & 64 != 0 { v | -1 << shift } else { v });
            }
        }
    }
    fn take(&mut self, n: usize) -> Answer<&'a [u8]> {
        let Some(s) = self.b.get(self.at..self.at + n) else { return wrong("an end in the middle") };
        self.at += n;
        Ok(s)
    }
    fn name(&mut self) -> Answer<&'a [u8]> {
        let n = self.number()? as usize;
        self.take(n)
    }
    fn limits(&mut self) -> Answer<()> {
        let flags = self.byte()?;
        self.number()?;
        if flags & 1 != 0 {
            self.number()?;
        }
        Ok(())
    }
}

fn put(out: &mut Vec<u8>, mut v: u32) {
    while v >= 128 {
        out.push(v as u8 | 128);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_signed(out: &mut Vec<u8>, mut v: i64) {
    loop {
        let c = (v & 127) as u8;
        v >>= 7;
        if (v == 0 && c & 64 == 0) || (v == -1 && c & 64 != 0) {
            out.push(c);
            return;
        }
        out.push(c | 128);
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Type {
    params: Vec<u8>,
    results: Vec<u8>,
}

/// One instruction: its number (with that after a prefix, `0xfc` and
/// `0xfd`, in the higher bits), and where its bytes are.
#[derive(Clone)]
struct Instr {
    op: u32,
    from: usize,
    to: usize,
    /// The number it names: a function, a type, a local, a label.
    index: u32,
}

const BLOCK: u32 = 0x02;
const LOOP: u32 = 0x03;
const IF: u32 = 0x04;
const ELSE: u32 = 0x05;
const END: u32 = 0x0b;
const BR: u32 = 0x0c;
const BR_IF: u32 = 0x0d;
const BR_TABLE: u32 = 0x0e;
const RETURN: u32 = 0x0f;
const CALL: u32 = 0x10;
const CALL_INDIRECT: u32 = 0x11;
const REF_FUNC: u32 = 0xd2;

/// The instructions of a body, or `None` when it has one that no code of
/// Dovy has: those that throw and catch, of Rust's crates, whose functions
/// are never left in the middle.
fn decode(b: &[u8], mut at: usize) -> Answer<Option<Vec<Instr>>> {
    let mut out = Vec::new();
    while at < b.len() {
        let mut r = Bytes { b, at };
        let from = at;
        let mut op = u32::from(r.byte()?);
        let mut index = 0;
        match op {
            0x00 | 0x01 | ELSE | END | RETURN | 0x1a | 0x1b | 0x45..=0xc4 | 0xd1 => {}
            BLOCK | LOOP | IF => {
                r.signed()?;
            }
            BR | BR_IF | CALL | 0x20..=0x26 | REF_FUNC | 0xd0 => index = r.number()?,
            BR_TABLE => {
                for _ in 0..r.number()? + 1 {
                    r.number()?;
                }
            }
            CALL_INDIRECT => {
                index = r.number()?;
                r.number()?;
            }
            0x1c => {
                for _ in 0..r.number()? {
                    r.byte()?;
                }
            }
            0x28..=0x3e => {
                r.number()?;
                r.number()?;
            }
            0x3f | 0x40 => {
                r.byte()?;
            }
            0x41 | 0x42 => {
                r.signed()?;
            }
            0x43 => {
                r.take(4)?;
            }
            0x44 => {
                r.take(8)?;
            }
            0xfc => {
                let more = r.number()?;
                op = op << 16 | more;
                match more {
                    0..=7 => {}
                    8 | 10 | 12 | 14 => {
                        r.number()?;
                        r.number()?;
                    }
                    9 | 11 | 13 | 15..=17 => {
                        index = r.number()?;
                    }
                    _ => return wrong("an instruction it does not know"),
                }
            }
            0xfd => {
                let more = r.number()?;
                op = op << 16 | more;
                match more {
                    0..=11 | 92 | 93 => {
                        r.number()?;
                        r.number()?;
                    }
                    12 | 13 => {
                        r.take(16)?;
                    }
                    21..=34 => {
                        r.byte()?;
                    }
                    84..=91 => {
                        r.number()?;
                        r.number()?;
                        r.byte()?;
                    }
                    14..=20 | 35..=83 | 94..=275 => {}
                    _ => return wrong("an instruction it does not know"),
                }
            }
            _ => return Ok(None),
        }
        out.push(Instr { op, from, to: r.at, index });
        at = r.at;
    }
    Ok(Some(out))
}

/// What a plain instruction takes from the stack, by how many, and what it
/// gives, if anything.
fn effect(op: u32) -> Answer<(usize, Option<u8>)> {
    Ok(match op {
        0x01 => (0, None),
        0x1a => (1, None),
        // Loads and stores.
        0x28 | 0x2c..=0x2f => (1, Some(I32)),
        0x29 | 0x30..=0x35 => (1, Some(I64)),
        0x2a => (1, Some(F32)),
        0x2b => (1, Some(F64)),
        0x36..=0x3e => (2, None),
        0x3f => (0, Some(I32)),
        0x40 => (1, Some(I32)),
        0x41 => (0, Some(I32)),
        0x42 => (0, Some(I64)),
        0x43 => (0, Some(F32)),
        0x44 => (0, Some(F64)),
        // Comparisons, then arithmetic, then conversions.
        0x45 | 0x50 => (1, Some(I32)),
        0x46..=0x4f | 0x51..=0x66 => (2, Some(I32)),
        0x67..=0x69 => (1, Some(I32)),
        0x6a..=0x78 => (2, Some(I32)),
        0x79..=0x7b => (1, Some(I64)),
        0x7c..=0x8a => (2, Some(I64)),
        0x8b..=0x91 => (1, Some(F32)),
        0x92..=0x98 => (2, Some(F32)),
        0x99..=0x9f => (1, Some(F64)),
        0xa0..=0xa6 => (2, Some(F64)),
        0xa7..=0xab | 0xbc | 0xc0 | 0xc1 => (1, Some(I32)),
        0xac..=0xb1 | 0xbd | 0xc2..=0xc4 => (1, Some(I64)),
        0xb2..=0xb6 | 0xbe => (1, Some(F32)),
        0xb7..=0xbb | 0xbf => (1, Some(F64)),
        0xd1 => (1, Some(I32)),
        REF_FUNC => (0, Some(FUNCREF)),
        0xfc_0000..=0xfc_0003 => (1, Some(I32)),
        0xfc_0004..=0xfc_0007 => (1, Some(I64)),
        0xfc_0008 | 0xfc_000a | 0xfc_000b | 0xfc_000c | 0xfc_000e => (3, None),
        0xfc_0009 | 0xfc_000d => (0, None),
        0xfc_000f => (2, Some(I32)),
        0xfc_0010 => (0, Some(I32)),
        0xfc_0011 => (3, None),
        0xfd_0000..=0xfd_ffff => vector(op & 0xffff)?,
        _ => return wrong("an instruction it does not know"),
    })
}

/// As [`effect`], for the instructions on vectors.
fn vector(op: u32) -> Answer<(usize, Option<u8>)> {
    Ok(match op {
        0..=10 | 92 | 93 => (1, Some(V128)),
        11 => (2, None),
        12 => (0, Some(V128)),
        13 | 14 => (2, Some(V128)),
        15..=20 => (1, Some(V128)),
        21 | 22 | 24 | 25 | 27 => (1, Some(I32)),
        29 => (1, Some(I64)),
        31 => (1, Some(F32)),
        33 => (1, Some(F64)),
        23 | 26 | 28 | 30 | 32 | 34 => (2, Some(V128)),
        35..=76 => (2, Some(V128)),
        77 => (1, Some(V128)),
        78..=81 => (2, Some(V128)),
        82 => (3, Some(V128)),
        83 => (1, Some(I32)),
        84..=87 => (2, Some(V128)),
        88..=91 => (2, None),
        94..=98 | 103..=106 | 116 | 117 | 122 | 124..=129 | 148 => (1, Some(V128)),
        99 | 100 | 131 | 132 | 163 | 164 | 195 | 196 => (1, Some(I32)),
        135..=138 | 160 | 161 | 167..=170 | 192 | 193 | 199..=202 => (1, Some(V128)),
        224 | 225 | 227 | 236 | 237 | 239 | 248..=255 => (1, Some(V128)),
        256 | 214..=219 | 101 | 102 | 107..=115 | 118..=121 | 123 => (2, Some(V128)),
        130 | 133 | 134 | 139..=147 | 149..=159 => (2, Some(V128)),
        165 | 166 | 171..=191 | 197 | 198 | 203..=213 | 220..=223 => (2, Some(V128)),
        228..=235 | 240..=247 => (2, Some(V128)),
        257..=260 => (1, Some(V128)),
        261..=268 => (3, Some(V128)),
        269..=274 => (2, Some(V128)),
        275 => (3, Some(V128)),
        _ => return wrong("an instruction it does not know"),
    })
}

/// What the program has, as far as it is needed here.
#[derive(Default)]
struct Module<'a> {
    types: Vec<Type>,
    /// The type of each function, those of the host first.
    funcs: Vec<u32>,
    imported: usize,
    globals: Vec<u8>,
    global_section: usize,
    tables: Vec<u8>,
    exports: Vec<(&'a [u8], u8, u32)>,
    /// The functions the tables hold.
    held: BTreeSet<u32>,
    bodies: Vec<&'a [u8]>,
    sections: Vec<(u8, &'a [u8])>,
}

fn constant(r: &mut Bytes<'_>, held: &mut BTreeSet<u32>) -> Answer<()> {
    let from = r.at;
    // The end of the expression is found by reading it.
    let mut at = from;
    loop {
        let mut one = Bytes { b: r.b, at };
        let op = one.byte()?;
        match op {
            0x0b => {
                r.at = one.at;
                return Ok(());
            }
            0x41 | 0x42 => {
                one.signed()?;
            }
            0x43 => {
                one.take(4)?;
            }
            0x44 => {
                one.take(8)?;
            }
            0xd2 => {
                held.insert(one.number()?);
            }
            0xd0 | 0x23 => {
                one.number()?;
            }
            0xfd => {
                one.number()?;
                one.take(16)?;
            }
            0x6a..=0x6c | 0x7c..=0x7e => {}
            _ => return wrong("a constant it does not know"),
        }
        at = one.at;
    }
}

fn parse(b: &[u8]) -> Answer<Module<'_>> {
    let mut m = Module::default();
    let mut r = Bytes { b, at: 8 };
    while r.at < b.len() {
        let id = r.byte()?;
        let body = r.name()?;
        m.sections.push((id, body));
        let mut s = Bytes { b: body, at: 0 };
        match id {
            1 => {
                for _ in 0..s.number()? {
                    if s.byte()? != 0x60 {
                        return wrong("a type it does not know");
                    }
                    let params = s.name()?.to_vec();
                    let results = s.name()?.to_vec();
                    m.types.push(Type { params, results });
                }
            }
            2 => {
                for _ in 0..s.number()? {
                    s.name()?;
                    s.name()?;
                    match s.byte()? {
                        0 => {
                            m.funcs.push(s.number()?);
                            m.imported += 1;
                        }
                        1 => {
                            m.tables.push(s.byte()?);
                            s.limits()?;
                        }
                        2 => s.limits()?,
                        3 => {
                            m.globals.push(s.byte()?);
                            s.byte()?;
                        }
                        _ => {
                            s.byte()?;
                            s.number()?;
                        }
                    }
                }
            }
            3 => {
                for _ in 0..s.number()? {
                    m.funcs.push(s.number()?);
                }
            }
            4 => {
                for _ in 0..s.number()? {
                    m.tables.push(s.byte()?);
                    s.limits()?;
                }
            }
            6 => {
                m.global_section = m.sections.len() - 1;
                for _ in 0..s.number()? {
                    m.globals.push(s.byte()?);
                    s.byte()?;
                    constant(&mut s, &mut m.held)?;
                }
            }
            7 => {
                for _ in 0..s.number()? {
                    let name = s.name()?;
                    m.exports.push((name, s.byte()?, s.number()?));
                }
            }
            9 => {
                for _ in 0..s.number()? {
                    let flags = s.number()?;
                    // Passive and declared segments have no place.
                    if flags & 1 == 0 {
                        if flags & 2 != 0 {
                            s.number()?;
                        }
                        constant(&mut s, &mut m.held)?;
                    }
                    if flags & 3 != 0 {
                        s.byte()?;
                    }
                    for _ in 0..s.number()? {
                        if flags & 4 != 0 {
                            constant(&mut s, &mut m.held)?;
                        } else {
                            m.held.insert(s.number()?);
                        }
                    }
                }
            }
            10 => {
                for _ in 0..s.number()? {
                    m.bodies.push(s.name()?);
                }
            }
            _ => {}
        }
    }
    Ok(m)
}

/// The program `b` with functions that can be left where they wait.
pub fn rewrite(b: &[u8]) -> Answer<Vec<u8>> {
    let m = parse(b)?;
    let exported = |name: &str| m.exports.iter().find(|e| e.0 == name.as_bytes()).map(|e| e.2);
    let Some(leave) = exported(LEAVE) else { return wrong("no function that parks") };
    let (resume, end) = (exported(RESUME), exported(AT_END));
    let Some(stack) = exported("__stack_pointer") else { return wrong("no stack pointer") };
    let Some(overflow) = exported(OVERFLOW) else { return wrong("no function for a stack used up") };
    let (state, frames) = (m.globals.len() as u32, m.globals.len() as u32 + 1);

    // Each function's locals and instructions.
    let mut code: Vec<Option<(Vec<u8>, Vec<Instr>)>> = Vec::new();
    for body in &m.bodies {
        let mut r = Bytes { b: body, at: 0 };
        let mut locals = Vec::new();
        for _ in 0..r.number()? {
            let n = r.number()?;
            let t = r.byte()?;
            locals.extend(std::iter::repeat_n(t, n as usize));
        }
        code.push(decode(body, r.at)?.map(|c| (locals, c)));
    }
    let mut held = m.held.clone();
    for (_, c) in code.iter().flatten() {
        held.extend(c.iter().filter(|i| i.op == REF_FUNC).map(|i| i.index));
    }

    // The functions a wait may be inside of: those that call one, by its
    // name or, for one that a table holds, by its type.
    let mut callers: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    let mut askers: BTreeMap<&Type, Vec<u32>> = BTreeMap::new();
    for (k, c) in code.iter().enumerate() {
        let f = (m.imported + k) as u32;
        let Some((_, c)) = c else { continue };
        if Some(f) == resume || Some(f) == end || HELPERS.iter().any(|h| exported(h) == Some(f)) {
            continue;
        }
        for i in c {
            match i.op {
                CALL => callers.entry(i.index).or_default().push(f),
                CALL_INDIRECT => askers.entry(&m.types[i.index as usize]).or_default().push(f),
                _ => {}
            }
        }
    }
    let mut waits = BTreeSet::from([leave]);
    let mut asked: BTreeSet<&Type> = BTreeSet::new();
    let mut todo = vec![leave];
    while let Some(f) = todo.pop() {
        let mut found = callers.get(&f).cloned().unwrap_or_default();
        let t = &m.types[m.funcs[f as usize] as usize];
        if held.contains(&f) && asked.insert(t) {
            found.extend(askers.get(t).into_iter().flatten());
        }
        for c in found {
            if waits.insert(c) {
                todo.push(c);
            }
        }
    }

    // The bodies, rewritten.
    let mut section = Vec::new();
    put(&mut section, m.bodies.len() as u32);
    for (k, body) in m.bodies.iter().enumerate() {
        let f = (m.imported + k) as u32;
        let new = if let Some(h) = HELPERS.iter().find(|h| exported(h) == Some(f)) {
            helper(h, state, frames, stack)
        } else if let (true, Some((locals, c))) = (waits.contains(&f), &code[k]) {
            let t = &m.types[m.funcs[f as usize] as usize];
            let mut w = Writer {
                m: &m,
                body,
                code: c,
                waits: &waits,
                asked: &asked,
                state,
                frames,
                room: Room { frames, stack, overflow },
                locals: t.params.iter().chain(locals).copied().collect(),
                params: t.params.len(),
                spare: BTreeMap::new(),
                out: Vec::new(),
                labels: Vec::new(),
                depth: 0,
                stack: Vec::new(),
                which: 0,
                ends: Vec::new(),
                firsts: Vec::new(),
                dead: Vec::new(),
                places: BTreeMap::new(),
                needed: BTreeMap::new(),
                room_for: 0,
            };
            w.function(&t.results)?
        } else if let (true, Some((_, c))) = (f != overflow, &code[k]) {
            let (room, mut new, mut done) = (Room { frames, stack, overflow }, Vec::new(), 0);
            for k in 0..c.len() {
                if room.taken(c, k) {
                    new.extend(&body[done..c[k].from]);
                    room.check(&mut new, c, k);
                    done = c[k].from;
                }
            }
            new.extend(&body[done..]);
            new
        } else {
            body.to_vec()
        };
        put(&mut section, new.len() as u32);
        section.extend(new);
    }

    let mut out = b[..8].to_vec();
    for (n, (id, body)) in m.sections.iter().enumerate() {
        let new: Vec<u8> = match id {
            6 if n == m.global_section => {
                let mut r = Bytes { b: body, at: 0 };
                let count = r.number()?;
                let mut s = Vec::new();
                put(&mut s, count + 2);
                s.extend(&body[r.at..]);
                // `(global (mut i32) (i32.const 0))`, twice.
                s.extend([I32, 1, 0x41, 0, 0x0b].repeat(2));
                s
            }
            7 => {
                let kept: Vec<_> = m.exports.iter().filter(|e| !EXPORTS.iter().any(|x| x.as_bytes() == e.0)).collect();
                let mut s = Vec::new();
                put(&mut s, kept.len() as u32);
                for (name, kind, index) in kept {
                    put(&mut s, name.len() as u32);
                    s.extend(*name);
                    s.push(*kind);
                    put(&mut s, *index);
                }
                s
            }
            10 => std::mem::take(&mut section),
            // The places in the code that these name moved.
            0 if body.get(1..).is_some_and(|b| b.starts_with(b".debug_")) => continue,
            _ => body.to_vec(),
        };
        out.push(*id);
        put(&mut out, new.len() as u32);
        out.extend(new);
    }
    Ok(out)
}

/// The body of one of the runtime's functions that ask for what only the
/// rewritten program has.
fn helper(name: &str, state: u32, frames: u32, stack: u32) -> Vec<u8> {
    let mut o = vec![0];
    let global = |o: &mut Vec<u8>, op: u8, g: u32| {
        o.push(op);
        put(o, g);
    };
    match name {
        // state = if state == 2 { 0 } else { 1 }
        LEAVE => {
            global(&mut o, 0x23, state);
            o.extend([0x41, 2, 0x47]);
            global(&mut o, 0x24, state);
        }
        "dovy_wasi_turns" => o.extend([0x41, 1]),
        // The value there was, and the new one.
        _ => {
            let g = match name {
                "dovy_wasi_state" => state,
                "dovy_wasi_frames" => frames,
                _ => stack,
            };
            global(&mut o, 0x23, g);
            o.extend([0x20, 0]);
            global(&mut o, 0x24, g);
        }
    }
    o.push(0x0b);
    o
}

/// What looks whether a function's frame has room on the stack, above the
/// locals of the functions left (`frames`).
struct Room {
    frames: u32,
    stack: u32,
    overflow: u32,
}

impl Room {
    /// Whether the instruction `k` takes a frame: the stack pointer less a
    /// number, kept in a local too, becomes the stack pointer.
    fn taken(&self, code: &[Instr], k: usize) -> bool {
        k >= 2 && (code[k].op, code[k].index) == (0x24, self.stack) && code[k - 1].op == 0x22 && code[k - 2].op == 0x6b
    }

    fn check(&self, out: &mut Vec<u8>, code: &[Instr], k: usize) {
        out.push(0x20);
        put(out, code[k - 1].index);
        out.push(0x23);
        put(out, self.frames);
        out.extend([0x6b, 0x41]);
        put_signed(out, i64::from(STACK_SIZE));
        out.extend([0x4b, 0x04, 0x40, 0x10]);
        put(out, self.overflow);
        out.push(0x0b);
    }
}

/// Rewrites one function.
struct Writer<'a> {
    m: &'a Module<'a>,
    body: &'a [u8],
    code: &'a [Instr],
    waits: &'a BTreeSet<u32>,
    asked: &'a BTreeSet<&'a Type>,
    state: u32,
    frames: u32,
    room: Room,
    /// The types of its parameters and locals, then of those added.
    locals: Vec<u8>,
    params: usize,
    /// The local that keeps the value at a height of the stack.
    spare: BTreeMap<(usize, u8), u32>,
    out: Vec<u8>,
    /// How many blocks were open in `out` outside each label.
    labels: Vec<u32>,
    depth: u32,
    /// The types of the values on the stack.
    stack: Vec<u8>,
    /// The local that says in which call the function was left.
    which: u32,
    /// For each instruction that opens a block or its `else`: its `else` or
    /// `end`; how many calls that may wait come before each instruction;
    /// and whether it is never reached.
    ends: Vec<usize>,
    firsts: Vec<u32>,
    dead: Vec<bool>,
    /// Where what the function keeps is, and which of its locals the calls
    /// that may wait still need after them, when each keeps those alone.
    places: BTreeMap<u32, u32>,
    needed: BTreeMap<usize, Needed>,
    room_for: u32,
}

/// Which locals, a bit for each.
type Needed = Vec<u64>;

/// In a function with many calls and many locals, one place that keeps them
/// all makes every local live at every call, over which a compiler that
/// gives them registers takes minutes. There each call keeps what is needed
/// after it.
const MANY: usize = 100_000;

/// Finds what each call that may wait needs after it, from the end of the
/// function back to its start.
struct Needs<'a, 'b> {
    w: &'a Writer<'b>,
    /// Where the block that ends at an instruction begins.
    begins: BTreeMap<usize, usize>,
    /// What is needed at each label, the innermost last.
    labels: Vec<Needed>,
    /// And at the start of each loop, as far as it is known.
    loops: BTreeMap<usize, Needed>,
    found: BTreeMap<usize, Needed>,
}

fn join(to: &mut Needed, from: &Needed) {
    for (a, b) in to.iter_mut().zip(from) {
        *a |= b;
    }
}

impl Needs<'_, '_> {
    /// What is needed before the instructions from `from` to before `to`,
    /// of what is needed after them.
    fn back(&mut self, from: usize, to: usize, mut set: Needed) -> Answer<Needed> {
        let mut k = to;
        while k > from {
            k -= 1;
            let i = &self.w.code[k];
            match i.op {
                END => {
                    let end = k;
                    k = self.begins[&end];
                    let middle = self.w.ends[k];
                    match self.w.code[k].op {
                        LOOP => loop {
                            let head = self.loops.entry(k).or_insert_with(|| vec![0; set.len()]).clone();
                            self.labels.push(head.clone());
                            let mut start = self.back(k + 1, end, set.clone())?;
                            self.labels.pop();
                            join(&mut start, &head);
                            if start == head {
                                set = head;
                                break;
                            }
                            self.loops.insert(k, start);
                        },
                        op => {
                            self.labels.push(set.clone());
                            let mut start = self.back(k + 1, middle, set.clone())?;
                            if middle != end {
                                let other = self.back(middle + 1, end, set)?;
                                join(&mut start, &other);
                            } else if op == IF {
                                join(&mut start, &set);
                            }
                            self.labels.pop();
                            set = start;
                        }
                    }
                }
                0x00 | RETURN => set.fill(0),
                BR => set = self.label(i.index),
                BR_IF => join(&mut set, &self.label(i.index)),
                BR_TABLE => {
                    let mut r = Bytes { b: self.w.body, at: i.from + 1 };
                    set.fill(0);
                    for _ in 0..r.number()? + 1 {
                        join(&mut set, &self.label(r.number()?));
                    }
                }
                0x20 => set[i.index as usize / 64] |= 1 << (i.index % 64),
                0x21 | 0x22 => set[i.index as usize / 64] &= !(1 << (i.index % 64)),
                _ if self.w.may_wait(i) => {
                    self.found.insert(k, set.clone());
                }
                _ => {}
            }
        }
        Ok(set)
    }

    fn label(&self, l: u32) -> Needed {
        self.labels[self.labels.len() - 1 - l as usize].clone()
    }
}

/// The label of the whole function's block, in which one is left.
const LEFT: u32 = 1;

impl Writer<'_> {
    fn op(&mut self, op: u8, n: u32) {
        self.out.push(op);
        put(&mut self.out, n);
    }
    fn get(&mut self, local: u32) {
        self.op(0x20, local);
    }
    fn set(&mut self, local: u32) {
        self.op(0x21, local);
    }
    fn number(&mut self, v: u32) {
        self.out.push(0x41);
        put_signed(&mut self.out, i64::from(v as i32));
    }
    fn open(&mut self, op: u8) {
        self.out.extend([op, 0x40]);
        self.depth += 1;
    }
    fn close(&mut self) {
        self.out.push(0x0b);
        self.depth -= 1;
    }
    /// Whether a fiber comes back: the state is 2.
    fn coming_back(&mut self) {
        self.op(0x23, self.state);
        self.number(2);
        self.out.push(0x46);
    }

    fn call_type(&self, i: &Instr) -> &Type {
        let t = if i.op == CALL { self.m.funcs[i.index as usize] } else { i.index };
        &self.m.types[t as usize]
    }
    fn may_wait(&self, i: &Instr) -> bool {
        match i.op {
            CALL => self.waits.contains(&i.index),
            CALL_INDIRECT => self.asked.contains(&self.m.types[i.index as usize]),
            _ => false,
        }
    }

    /// The parameters and results of a block.
    fn block_type(&self, i: &Instr) -> Answer<(Vec<u8>, Vec<u8>)> {
        let mut r = Bytes { b: self.body, at: i.from + 1 };
        let t = r.signed()?;
        Ok(match t {
            -64 => (Vec::new(), Vec::new()),
            t if t < 0 => (Vec::new(), vec![(t & 127) as u8]),
            t => {
                let t = &self.m.types[t as usize];
                (t.params.clone(), t.results.clone())
            }
        })
    }

    /// Where each block ends, what is never reached, and where the calls
    /// that may wait are.
    fn look(&mut self) {
        let n = self.code.len();
        self.ends = vec![0; n];
        self.firsts = vec![0; n + 1];
        self.dead = vec![false; n];
        // The blocks around: where each begins, and whether what comes next
        // in it is never reached; `None` for one that is itself not.
        let mut open: Vec<(usize, bool)> = vec![(usize::MAX, false)];
        let mut calls = 0;
        for k in 0..n {
            let i = &self.code[k];
            let last = open.len() - 1;
            let dead = open[last].1;
            self.firsts[k] = calls;
            match i.op {
                BLOCK | LOOP | IF => {
                    self.dead[k] = dead;
                    open.push((k, dead));
                }
                ELSE => {
                    let (from, _) = open[last];
                    self.ends[from] = k;
                    self.dead[k] = self.dead[from];
                    open[last] = (k, self.dead[from]);
                }
                END => {
                    let (from, _) = open.pop().unwrap_or((usize::MAX, false));
                    if from != usize::MAX {
                        self.ends[from] = k;
                        self.dead[k] = self.dead[from];
                    }
                }
                _ => {
                    self.dead[k] = dead;
                    if !dead && self.may_wait(i) {
                        calls += 1;
                    }
                    if matches!(i.op, 0x00 | BR | BR_TABLE | RETURN) {
                        open[last].1 = true;
                    }
                }
            }
        }
        self.firsts[n] = calls;
    }

    /// The local for the value at `height` of the stack, of the type `t`.
    fn spare(&mut self, height: usize, t: u8) -> u32 {
        let next = self.locals.len() as u32;
        *self.spare.entry((height, t)).or_insert_with(|| {
            self.locals.push(t);
            next
        })
    }
    /// Takes the values from the height `from` off the stack into locals.
    fn spill(&mut self, from: usize) {
        for h in (from..self.stack.len()).rev() {
            let l = self.spare(h, self.stack[h]);
            self.set(l);
        }
    }
    /// And puts them back.
    fn unspill(&mut self, from: usize, to: usize) {
        for h in from..to {
            let l = self.spare(h, self.stack[h]);
            self.get(l);
        }
    }
    /// The values from `base` to `under`, which are in locals, go below the
    /// results, which are on the stack.
    fn tuck(&mut self, base: usize, under: usize) {
        if base < under {
            self.spill(under);
            self.unspill(base, self.stack.len());
        }
    }

    /// Whether each call keeps what is needed after it, and what that is.
    fn needs(&mut self) -> Answer<()> {
        let calls = self.firsts[self.code.len()] as usize;
        if calls * self.locals.len() < MANY {
            return Ok(());
        }
        let last = self.code.len() - 1;
        let mut begins = BTreeMap::new();
        for k in 0..last {
            if matches!(self.code[k].op, BLOCK | LOOP | IF) {
                begins.insert(self.end_of(k), k);
            }
        }
        let none = vec![0; self.locals.len().div_ceil(64)];
        let mut n =
            Needs { w: self, begins, labels: vec![none.clone()], loops: BTreeMap::new(), found: BTreeMap::new() };
        n.back(0, last, none)?;
        self.needed = n.found;
        Ok(())
    }

    /// Where the local `l` is kept.
    fn place(&mut self, l: u32) -> u32 {
        let t = self.locals[l as usize];
        let next = self.room_for;
        let at = *self.places.entry(l).or_insert(next);
        if at == next {
            self.room_for += match t {
                I32 | F32 => 4,
                I64 | F64 => 8,
                _ => 16,
            };
        }
        at
    }

    fn keep(&mut self, l: u32) {
        let at = self.place(l);
        self.op(0x23, self.frames);
        self.get(l);
        match self.locals[l as usize] {
            I32 => self.out.extend([0x36, 2]),
            I64 => self.out.extend([0x37, 3]),
            F32 => self.out.extend([0x38, 2]),
            F64 => self.out.extend([0x39, 3]),
            _ => self.out.extend([0xfd, 11, 0]),
        }
        put(&mut self.out, at);
    }

    /// After the call `k`: leave the function when the fiber leaves. What
    /// is under the call's results on the stack is in locals up to `under`.
    fn leave(&mut self, k: usize, under: usize) {
        self.op(0x23, self.state);
        let Some(needed) = self.needed.remove(&k) else {
            // `$left` is the outermost block.
            self.op(BR_IF as u8, self.depth - LEFT);
            return;
        };
        self.open(0x04);
        for (n, word) in needed.iter().enumerate() {
            for b in 0..64 {
                if word >> b & 1 != 0 {
                    self.keep(n as u32 * 64 + b);
                }
            }
        }
        for h in 0..under {
            let l = self.spare(h, self.stack[h]);
            self.keep(l);
        }
        if self.code[k].op == CALL_INDIRECT {
            let h = self.stack.len() - 1;
            let l = self.spare(h, self.stack[h]);
            self.keep(l);
        }
        self.keep(self.which);
        self.op(BR as u8, self.depth - LEFT);
        self.close();
    }

    fn function(&mut self, results: &[u8]) -> Answer<Vec<u8>> {
        self.look();
        self.needs()?;
        let each = !self.needed.is_empty();
        self.which = self.locals.len() as u32;
        self.locals.push(I32);
        // block $left; block $body (the function's own label)
        self.open(0x02);
        // Its body is written first, to know the locals.
        let before = std::mem::take(&mut self.out);
        self.out.push(0x02);
        match results {
            [] => self.out.push(0x40),
            [t] => self.out.push(*t),
            _ => {
                let Some(t) = self.m.types.iter().position(|t| t.params.is_empty() && t.results == results) else {
                    return wrong("a function of several results");
                };
                put_signed(&mut self.out, t as i64);
            }
        }
        self.depth += 1;
        self.labels.push(self.depth);
        self.block(0, self.code.len() - 1)?;
        self.close();
        self.out.push(RETURN as u8);
        let body = std::mem::replace(&mut self.out, before);

        if !each {
            for l in 0..self.locals.len() as u32 {
                self.place(l);
            }
        }
        let saved: Vec<(u32, u32)> = self.places.iter().map(|(&l, &at)| (l, at)).collect();
        let size = self.room_for.next_multiple_of(16);
        self.coming_back();
        self.open(0x04);
        self.op(0x23, self.frames);
        self.number(size);
        self.out.push(0x6b);
        self.op(0x24, self.frames);
        for &(l, at) in &saved {
            self.op(0x23, self.frames);
            match self.locals[l as usize] {
                I32 => self.out.extend([0x28, 2]),
                I64 => self.out.extend([0x29, 3]),
                F32 => self.out.extend([0x2a, 2]),
                F64 => self.out.extend([0x2b, 3]),
                V128 => self.out.extend([0xfd, 0, 0]),
                _ => return wrong("a local of a type it does not know"),
            }
            put(&mut self.out, at);
            self.set(l);
        }
        self.close();
        self.out.extend(body);
        self.close();
        // Left: its locals are kept, and what it returns is not looked at.
        if !each {
            for &(l, _) in &saved {
                self.keep(l);
            }
        }
        self.op(0x23, self.frames);
        self.number(size);
        self.out.push(0x6a);
        self.op(0x24, self.frames);
        for t in results {
            match *t {
                I32 => self.out.extend([0x41, 0]),
                I64 => self.out.extend([0x42, 0]),
                F32 => self.out.extend([0x43, 0, 0, 0, 0]),
                F64 => self.out.extend([0x44, 0, 0, 0, 0, 0, 0, 0, 0]),
                V128 => {
                    self.out.extend([0xfd, 12]);
                    self.out.extend([0; 16]);
                }
                _ => return wrong("a result of a type it does not know"),
            }
        }
        self.out.push(0x0b);

        let own = &self.locals[self.params..];
        let mut runs: Vec<(u32, u8)> = Vec::new();
        for &t in own {
            match runs.last_mut() {
                Some(r) if r.1 == t => r.0 += 1,
                _ => runs.push((1, t)),
            }
        }
        let mut whole = Vec::new();
        put(&mut whole, runs.len() as u32);
        for (n, t) in runs {
            put(&mut whole, n);
            whole.push(t);
        }
        whole.append(&mut self.out);
        Ok(whole)
    }

    /// The instructions from `from` to before `to`, the inside of a block.
    fn block(&mut self, from: usize, to: usize) -> Answer<()> {
        // What in it may be left in the middle, in order: calls, and blocks
        // with such calls inside.
        let mut parts: Vec<(usize, u32)> = Vec::new();
        let mut k = from;
        while k < to {
            let i = &self.code[k];
            let opens = matches!(i.op, BLOCK | LOOP | IF);
            let last = if opens { self.end_of(k) } else { k };
            if !self.dead[k] && self.firsts[k] != self.firsts[last + 1] {
                parts.push((k, self.firsts[last + 1]));
            }
            k = last + 1;
        }
        if !parts.is_empty() {
            for _ in &parts {
                self.open(0x02);
            }
            self.coming_back();
            self.open(0x04);
            self.get(self.which);
            let first = self.firsts[from];
            if first != 0 {
                self.number(first);
                self.out.push(0x6b);
            }
            self.out.push(BR_TABLE as u8);
            // The label of each call's part, the first part's nearest; the
            // last one also stands for any other number.
            let mut to_part = Vec::new();
            let mut c = first;
            for (n, &(_, end)) in parts.iter().enumerate() {
                while c < end {
                    to_part.push(n as u32 + 1);
                    c += 1;
                }
            }
            put(&mut self.out, to_part.len() as u32 - 1);
            for l in to_part {
                put(&mut self.out, l);
            }
            self.close();
        }
        let base = self.stack.len();
        let mut parts = parts.into_iter().peekable();
        let mut k = from;
        while k < to {
            if self.dead[k] {
                k = if matches!(self.code[k].op, BLOCK | LOOP | IF) { self.end_of(k) } else { k } + 1;
                continue;
            }
            if parts.next_if(|p| p.0 == k).is_some() {
                k = self.part(k, base)?;
            } else {
                k = self.plain(k)?;
            }
        }
        Ok(())
    }

    /// The `end` of the block that begins at `k`.
    fn end_of(&self, k: usize) -> usize {
        let e = self.ends[k];
        if self.code[e].op == ELSE { self.ends[e] } else { e }
    }

    /// An instruction in which the function may be left: a call, or a block
    /// with one inside. All that is on the stack is in locals before it.
    fn part(&mut self, k: usize, base: usize) -> Answer<usize> {
        let i = self.code[k].clone();
        if matches!(i.op, CALL | CALL_INDIRECT) {
            let t = self.call_type(&i).clone();
            self.spill(base);
            self.close();
            let takes = t.params.len() + usize::from(i.op == CALL_INDIRECT);
            let under = self.stack.len() - takes;
            self.unspill(under, self.stack.len());
            self.number(self.firsts[k]);
            self.set(self.which);
            self.out.extend(&self.body[i.from..i.to]);
            self.leave(k, under);
            self.stack.truncate(under);
            self.stack.extend(&t.results);
            self.tuck(base, under);
            return Ok(k + 1);
        }
        let (params, results) = self.block_type(&i)?;
        if !params.is_empty() {
            return wrong("a block with parameters");
        }
        let end = self.end_of(k);
        self.spill(base);
        self.close();
        if i.op == IF {
            // Coming back, the branch is that of the call it was in.
            let t = self.stack.pop().unwrap_or(I32);
            let c = self.spare(self.stack.len(), t);
            self.get(self.which);
            self.number(self.firsts[self.ends[k]]);
            self.out.push(0x49);
            self.get(c);
            self.coming_back();
            self.out.push(0x1b);
        }
        let under = self.stack.len();
        self.out.extend(&self.body[i.from..i.to]);
        self.depth += 1;
        self.labels.push(self.depth);
        let middle = self.ends[k];
        self.block(k + 1, middle)?;
        if middle != end {
            self.out.push(ELSE as u8);
            self.stack.truncate(under);
            self.block(middle + 1, end)?;
        }
        self.labels.pop();
        self.close();
        self.stack.truncate(under);
        self.stack.extend(&results);
        self.tuck(base, under);
        Ok(end + 1)
    }

    fn take(&mut self, n: usize) -> Answer<()> {
        if self.stack.len() < n {
            return wrong("a stack it does not follow");
        }
        self.stack.truncate(self.stack.len() - n);
        Ok(())
    }

    /// The label `l` of the program, from here.
    fn label(&self, l: u32) -> u32 {
        self.depth - self.labels[self.labels.len() - 1 - l as usize]
    }

    /// An instruction in which the function is never left.
    fn plain(&mut self, k: usize) -> Answer<usize> {
        let i = self.code[k].clone();
        let bytes = &self.body[i.from..i.to];
        match i.op {
            BLOCK | LOOP | IF => {
                let (params, results) = self.block_type(&i)?;
                if i.op == IF {
                    self.take(1)?;
                }
                self.out.extend(bytes);
                self.depth += 1;
                self.labels.push(self.depth);
                let under = self.stack.len() - params.len();
                let (middle, end) = (self.ends[k], self.end_of(k));
                self.block(k + 1, middle)?;
                if middle != end {
                    self.out.push(ELSE as u8);
                    self.stack.truncate(under);
                    self.stack.extend(&params);
                    self.block(middle + 1, end)?;
                }
                self.labels.pop();
                self.close();
                self.stack.truncate(under);
                self.stack.extend(&results);
                return Ok(end + 1);
            }
            BR | BR_IF => {
                if i.op == BR_IF {
                    self.take(1)?;
                }
                self.op(i.op as u8, self.label(i.index));
            }
            BR_TABLE => {
                let mut r = Bytes { b: self.body, at: i.from + 1 };
                let n = r.number()?;
                self.op(BR_TABLE as u8, n);
                for _ in 0..n + 1 {
                    let l = self.label(r.number()?);
                    put(&mut self.out, l);
                }
            }
            0x00 | RETURN => self.out.extend(bytes),
            CALL | CALL_INDIRECT => {
                let t = self.call_type(&i).clone();
                self.out.extend(bytes);
                self.take(t.params.len() + usize::from(i.op == CALL_INDIRECT))?;
                self.stack.extend(&t.results);
            }
            0x1b | 0x1c => {
                self.out.extend(bytes);
                self.take(2)?;
            }
            0x20 => {
                self.out.extend(bytes);
                self.stack.push(self.locals[i.index as usize]);
            }
            0x21 | 0x24 => {
                if self.room.taken(self.code, k) {
                    self.room.check(&mut self.out, self.code, k);
                }
                self.out.extend(bytes);
                self.take(1)?;
            }
            0x22 => self.out.extend(bytes),
            0x23 => {
                self.out.extend(bytes);
                self.stack.push(self.m.globals[i.index as usize]);
            }
            0x25 => {
                self.out.extend(bytes);
                self.take(1)?;
                self.stack.push(self.m.tables[i.index as usize]);
            }
            0x26 => {
                self.out.extend(bytes);
                self.take(2)?;
            }
            0xd0 => {
                self.out.extend(bytes);
                self.stack.push(i.index as u8);
            }
            op => {
                let (takes, gives) = effect(op)?;
                self.out.extend(bytes);
                self.take(takes)?;
                self.stack.extend(gives);
            }
        }
        Ok(k + 1)
    }
}
