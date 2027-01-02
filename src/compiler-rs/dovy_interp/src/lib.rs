// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The reference MIR interpreter (chapter 21.8): what a program means,
//! computed directly from its MIR, with nothing of either code generator.
//! Differential tests run programs here and compiled, and every
//! difference is a bug in one of them.
//!
//! It is strict where machine code is not. Memory is a set of blocks (each
//! heap allocation, each local of each call, each constant), and an
//! address names a block and an offset in it: reading outside a block, or
//! from one that was freed, stops the program with a fault, as does any
//! other undefined step, where a compiled program would go on with
//! whatever it read. The runtime library is modelled here too, from its
//! specification: reference counts with the same bits, the cycle
//! collector's trial deletion, failures and their stack traces, strings
//! and lists. What it does not model yet (fibers, C calls, the clock) it
//! reports as unsupported rather than guessing.

mod child;
mod fibers;

use std::collections::HashMap;

use dovy_mir::{
    Abi, Base, BinOp, Callee, Const, FuncId, Function, Loc, MTy, Num, Operand, Place, Program, RuntimeFn, Rvalue,
    Statement, Stmt, Terminator, TrapKind, UnOp,
};

/// What running a program gave.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub status: i32,
}

/// Why the interpreter could not give an outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The program uses something the interpreter does not model yet.
    Unsupported(String),
    /// The program did something undefined: a bug in the compiler that
    /// produced its MIR.
    Fault(String),
    /// It ran longer than its step limit.
    TooLong,
    /// A script run reached one of the limits of its `ScriptRun`: `time`,
    /// `depth` or `output`.
    Limit(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unsupported(what) => write!(f, "not supported by the interpreter yet: {what}"),
            Error::Fault(what) => write!(f, "undefined behaviour in the MIR: {what}"),
            Error::TooLong => write!(f, "the program ran past the interpreter's step limit"),
            Error::Limit(what) => write!(f, "the script reached its {what} limit"),
        }
    }
}

/// How the program is run.
pub struct Options<'a> {
    pub args: &'a [String],
    /// The standard input: these bytes, or the process's own, read only
    /// when the program reads a line.
    pub stdin: Input<'a>,
    /// Statements to run at most.
    pub steps: u64,
    /// Fail a program that ends with blocks not freed (`DOVY_CHECK_LEAKS`).
    pub check_leaks: bool,
    /// Without a seed, fibers run in a fixed order; with one, the
    /// scheduler picks among the ready fibers, and preempts, at random,
    /// the same way for the same seed.
    pub schedule_seed: Option<u64>,
    /// Limits and the host channel of a script run (chapter 31): see
    /// `ScriptRun`. `None` for a program.
    pub script: Option<ScriptRun>,
}

/// What a script host (`dovy script-worker`, chapter 31.10) adds to a run.
#[derive(Clone)]
pub struct ScriptRun {
    /// A printed line that starts with these bytes is not output: the rest
    /// goes to `host`, and its answer is the next line `readLine()` gives.
    pub marker: Vec<u8>,
    pub host: std::sync::Arc<dyn Fn(&[u8]) -> Vec<u8> + Send + Sync>,
    /// The run stops with `Error::Limit("time")` past this instant,
    /// checked every 1,024 statements, so a loop without calls stops too.
    pub deadline: Option<std::time::Instant>,
    /// Calls that may be under way at once, else `Error::Limit("depth")`.
    pub depth: usize,
    /// Bytes the run may print, else `Error::Limit("output")`.
    pub output: usize,
    /// The function to run instead of `fun main`, by its Dovy name.
    pub entry: Option<String>,
    /// Bytes of heap the run may hold at once, else `Error::Limit("memory")`;
    /// 0 for no limit.
    pub memory: usize,
    /// Tasks that may run at once beside the run's own, else
    /// `Error::Limit("tasks")`; 0 for no limit.
    pub tasks: usize,
}

/// Where `readLine()` reads from.
#[derive(Clone, Copy)]
pub enum Input<'a> {
    Bytes(&'a [u8]),
    Process,
}

/// Run `program` from its `fun main`.
///
/// A call in the program is a call here, so the interpreter runs on a
/// thread of its own with a stack deep enough for the recursion compiled
/// code allows.
pub fn run(program: &Program, options: &Options<'_>) -> Result<Outcome, Error> {
    std::thread::scope(|s| {
        std::thread::Builder::new()
            .name("dovy-interp".into())
            .stack_size(STACK_BYTES)
            .spawn_scoped(s, || run_here(program, options))
            .map_err(|e| Error::Unsupported(format!("a thread for the interpreter: {e}")))?
            .join()
            .unwrap_or_else(|_| Err(Error::Fault("the interpreter panicked".into())))
    })
}

/// The interpreter thread's stack: reserved, and touched only as deep as
/// the program goes.
const STACK_BYTES: usize = 1 << 30;

fn run_here(program: &Program, options: &Options<'_>) -> Result<Outcome, Error> {
    let mut m = Machine::new(program, options)?;
    let result = run_main(&mut m, options);
    // Every fiber's thread uses the machine: none may outlive it.
    m.stop_fibers();
    result.map(|()| std::mem::take(&mut m.out))
}

fn run_main(m: &mut Machine<'_>, options: &Options<'_>) -> Result<(), Error> {
    let program = m.p;
    let named = options.script.as_ref().and_then(|s| s.entry.as_deref());
    let entry = match named {
        Some(name) => program
            .functions
            .iter()
            .position(|f| f.name == name || f.name.ends_with(&format!(".{name}")))
            .map(|i| FuncId(i as u32))
            .ok_or_else(|| Error::Unsupported(format!("no function `{name}` in the program")))?,
        None => program.entry.ok_or_else(|| Error::Unsupported("a program without `fun main`".into()))?,
    };
    let mut result = m.call(entry, &[], None);
    if m.over_memory {
        result = Err(Raise::Error(Error::Limit("memory")));
    }
    match result {
        Ok(_) => {}
        Err(Raise::Failure(f)) => {
            let text = m.failure_text_all(f)?;
            m.out.stderr.extend_from_slice(&text);
            m.out.status = FAILURE_STATUS;
            return Ok(());
        }
        Err(Raise::Exit(status)) => {
            m.out.status = status;
            return Ok(());
        }
        Err(Raise::Error(e)) => return Err(e),
        Err(Raise::Stop) => return Err(Error::Fault("the main fiber was stopped".into())),
    }
    // As the runtime's `dovy_rt_main`: the cycles still alive, then the
    // `lazy let` values, again until a round releases none, then the leak
    // check.
    let finish = (|| -> Result<(), Raise> {
        m.drop_task_failure()?;
        let scope = std::mem::take(&mut m.sched.fibers[m.sched.cur].scope);
        m.release(scope)?;
        // The tasks that still run read what is released below.
        while m.release_once(true)? {}
        let mut rounds = 0;
        loop {
            // Those of a `TaskScope` that a `lazy let` holds run until it is
            // released: what they leave is freed on the next round.
            let running = m.sched.tasks_live();
            if !running {
                m.epoch_depth = 0;
            }
            m.adopt_ended();
            m.flush_retired()?;
            m.collect(true)?;
            let onces = m.release_onces()?;
            rounds += 1;
            // As the runtime's `LAST_ROUNDS`.
            if !onces && running == m.sched.tasks_live() && (m.cycles.roots.is_empty() || rounds >= 100) {
                break;
            }
        }
        Ok(())
    })();
    match finish {
        Ok(()) => {}
        Err(Raise::Exit(status)) => {
            m.out.status = status;
            return Ok(());
        }
        Err(Raise::Failure(f)) => {
            let text = m.failure_text_all(f)?;
            m.out.stderr.extend_from_slice(&text);
            m.out.status = FAILURE_STATUS;
            return Ok(());
        }
        Err(Raise::Error(e)) => return Err(e),
        Err(Raise::Stop) => return Err(Error::Fault("the main fiber was stopped".into())),
    }
    if options.check_leaks && m.live > 0 {
        m.out.stderr.extend_from_slice(format!("leak check: {} block(s) not freed\n", m.live).as_bytes());
        m.out.status = FAILURE_STATUS;
        return Ok(());
    }
    m.out.status = m.exit_status as i32;
    Ok(())
}

const FAILURE_STATUS: i32 = 70;
const PRELUDE: &str = "<prelude>";
const MAX_FRAMES: usize = 64;
/// How many sites an error return trace keeps, as in the runtime.
const ERR_SITES: usize = 16;
const THRESHOLD: usize = 10_000;

/// How many candidates start the next collection, after one that started at
/// `limit` looked at `marked` blocks and freed `freed` of them: as in the
/// runtime (`cycles.rs`).
fn next_limit(limit: usize, marked: usize, freed: usize) -> usize {
    if freed >= marked / 8 { THRESHOLD } else { (2 * limit).min(marked - freed).max(THRESHOLD) }
}

// The count word of a block, as the runtime lays it out.
const STRONG: u64 = 0xFFFF_FFFF;
const WEAK_ONE: u64 = 1 << 32;
const WEAK: u64 = 0x07FF_FFFF << 32;
const ATOMIC: u64 = 1 << 59;
const COLOR_SHIFT: u32 = 60;
const COLOR: u64 = 3 << COLOR_SHIFT;
const BUFFERED: u64 = 1 << 62;
const IMMORTAL: u64 = 1 << 63;
const BLACK: u64 = 0;
const GRAY: u64 = 1;
const WHITE: u64 = 2;
const PURPLE: u64 = 3;

/// Block ids from here on name functions: their addresses can be stored
/// and called, but not read.
const FUNC_BLOCKS: u64 = 0xF000_0000;
/// The visitor the runtime passes to trace functions.
const VISITOR: u64 = 0xEFFF_FFFF;

/// How a call or statement ended early.
enum Raise {
    /// A Dovy failure, a counted block.
    Failure(u64),
    /// The program exits with this status.
    Exit(i32),
    Error(Error),
    /// The program ended while this fiber waited: unwind its thread.
    Stop,
}

impl From<Error> for Raise {
    fn from(e: Error) -> Raise {
        Raise::Error(e)
    }
}

fn fault<T>(what: impl Into<String>) -> Result<T, Raise> {
    Err(Raise::Error(Error::Fault(what.into())))
}

fn unsupported<T>(what: impl Into<String>) -> Result<T, Raise> {
    Err(Raise::Error(Error::Unsupported(what.into())))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Heap,
    Frame,
    Static,
}

struct Block {
    bytes: Vec<u8>,
    kind: Kind,
}

/// A fiber's cycle collector (chapter 10.12), as in the runtime: its
/// candidate roots; whether garbage that holds an object to close waits;
/// how many candidates start a collection.
struct Cycles {
    roots: Vec<u64>,
    collecting: bool,
    waiting: bool,
    limit: usize,
}

impl Default for Cycles {
    fn default() -> Cycles {
        Cycles { roots: Vec::new(), collecting: false, waiting: false, limit: THRESHOLD }
    }
}

/// What the program did, for `runtime.stats()` (chapter 20.10): the counts
/// an interpreter without threads, a reactor or a pool of blocks has.
#[derive(Default)]
struct Counted {
    allocated: u64,
    allocated_bytes: u64,
    freed: u64,
    freed_bytes: u64,
    switches: u64,
    channel_waits: u64,
    other_waits: u64,
    task_waits: u64,
    atomic_retries: u64,
    read: u64,
    written: u64,
    cycle_runs: u64,
    cycles_examined: u64,
    cycles_freed: u64,
    cycle_nanos: u64,
    cycle_longest: u64,
}

/// A call in progress, for stack traces.
struct Frame {
    func: FuncId,
    at: Loc,
}

/// How many blocks are freed after one before its number is used again.
const QUARANTINE: usize = 1 << 20;

struct Machine<'p> {
    p: &'p Program,
    /// Block `i` has address `i << 32`; block 0 is never used, so null is
    /// no block.
    blocks: Vec<Option<Block>>,
    /// The numbers of freed blocks, oldest first. One is used again only
    /// once `QUARANTINE` blocks were freed after it, so that a use after
    /// free still faults in practice, while a program that allocates
    /// without end does not grow the table without end.
    freed: std::collections::VecDeque<u32>,
    data: Vec<u64>,
    vtables: Vec<u64>,
    type_infos: Vec<u64>,
    globals: Vec<u64>,
    /// Blocks allocated and not freed.
    live: usize,
    /// Bytes of the heap blocks allocated and not freed.
    heap: usize,
    /// Whether an allocation went past the script's memory limit: it got an
    /// empty block, and the statement under way stops with the limit.
    over_memory: bool,
    counted: Counted,
    out: Outcome,
    stdin: Vec<u8>,
    stdin_at: usize,
    /// Operations of lock-free collections under way, over all fibers,
    /// and the words retired meanwhile: released once none is, and the
    /// fiber holds no lock (28.4).
    epoch_depth: usize,
    retired: Vec<u64>,
    /// Read the process's standard input as the program asks.
    stdin_process: bool,
    args: Vec<String>,
    exit_status: i64,
    /// The status of the last file operation (`RuntimeFn::FsStatus`).
    fs_status: i64,
    steps: u64,
    limit: u64,
    script: Option<ScriptRun>,
    stack: Vec<Frame>,
    /// The current fiber's cycle collector, and what a trace found.
    cycles: Cycles,
    found: Vec<u64>,
    /// The `lazy let` cells used, to release their values at the end.
    onces: Vec<u64>,
    /// Those left of a pass of the end of the program over them, while
    /// tasks still run, and how many times later ones joined it: as the
    /// runtime's `next_once`.
    once_pass: Vec<u64>,
    once_joins: u32,
    /// The cells whose value may hold a task.
    once_tasks: std::collections::HashSet<u64>,
    /// The one that holds the program's root scope, once it is computed.
    root_scope: Option<u64>,
    /// The root scopes closed in a row at the end of the program.
    root_ends: u32,
    /// The text of each live failure block, by address.
    failure_texts: HashMap<u64, Vec<u8>>,
    /// Failures an owner raises itself, or attached to the first failure
    /// of a call's tasks: a task's drop does not report them (11.3).
    owned_failures: std::collections::HashSet<u64>,
    /// Blocks whose last reference went, destroyed as a work list.
    dying: Vec<u64>,
    dying_busy: bool,
    /// How many `close()` calls of dying objects run, one inside the other.
    closing: u32,
    sched: fibers::Sched,
}

fn addr(block: u64, offset: u64) -> u64 {
    (block << 32) | offset
}

fn mask(v: u64, ty: MTy) -> u64 {
    match ty {
        MTy::I8 => v & 0xFF,
        MTy::I16 => v & 0xFFFF,
        MTy::I32 | MTy::F32 => v & 0xFFFF_FFFF,
        _ => v,
    }
}

/// When the first program of this process started.
static START: std::sync::OnceLock<std::time::SystemTime> = std::sync::OnceLock::new();

impl<'p> Machine<'p> {
    fn new(p: &'p Program, options: &Options<'_>) -> Result<Machine<'p>, Error> {
        START.get_or_init(std::time::SystemTime::now);
        if p.ptr_bytes != 8 {
            return Err(Error::Unsupported("targets with 4-byte pointers".into()));
        }
        let mut m = Machine {
            p,
            blocks: vec![None],
            freed: std::collections::VecDeque::new(),
            data: Vec::new(),
            vtables: Vec::new(),
            type_infos: Vec::new(),
            globals: Vec::new(),
            live: 0,
            counted: Counted::default(),
            heap: 0,
            over_memory: false,
            out: Outcome::default(),
            stdin: match options.stdin {
                Input::Bytes(b) => b.to_vec(),
                Input::Process => Vec::new(),
            },
            stdin_at: 0,
            epoch_depth: 0,
            retired: Vec::new(),
            stdin_process: matches!(options.stdin, Input::Process),
            args: options.args.to_vec(),
            exit_status: 0,
            fs_status: 0,
            steps: 0,
            limit: options.steps,
            script: options.script.clone(),
            stack: Vec::new(),
            cycles: Cycles::default(),
            found: Vec::new(),
            onces: Vec::new(),
            once_pass: Vec::new(),
            once_joins: 0,
            once_tasks: std::collections::HashSet::new(),
            root_scope: None,
            root_ends: 0,
            failure_texts: HashMap::new(),
            owned_failures: Default::default(),
            dying: Vec::new(),
            dying_busy: false,
            closing: 0,
            sched: fibers::Sched::new(options.schedule_seed),
        };
        for bytes in &p.data {
            let a = m.block(bytes.len().max(1), Kind::Static);
            m.bytes_mut(a, bytes.len()).map_err(err)?.copy_from_slice(bytes);
            m.data.push(a);
        }
        for _ in 0..p.globals {
            let a = m.block(dovy_mir::GLOBAL_BYTES as usize, Kind::Static);
            m.globals.push(a);
        }
        // Method tables and type information hold one another's addresses:
        // make the blocks first, then fill them.
        let word = 8usize;
        for vt in &p.vtables {
            let a = m.block(word * (dovy_mir::VTABLE_HEADER_WORDS as usize + vt.funcs.len()), Kind::Static);
            m.vtables.push(a);
        }
        for info in &p.type_infos {
            let a = m.block(word * (dovy_mir::TYPE_INFO_WORDS as usize + info.methods.len()), Kind::Static);
            m.type_infos.push(a);
        }
        for (i, vt) in p.vtables.iter().enumerate() {
            let a = m.vtables[i];
            m.store(a, MTy::I64, vt.type_id).map_err(err)?;
            m.store(a + 8, MTy::I64, u64::from(vt.obj_offset)).map_err(err)?;
            for (k, f) in vt.funcs.iter().enumerate() {
                let at = a + 8 * (dovy_mir::VTABLE_HEADER_WORDS as u64 + k as u64);
                m.store(at, MTy::Ptr, func_addr(*f)).map_err(err)?;
            }
        }
        for (i, info) in p.type_infos.iter().enumerate() {
            let a = m.type_infos[i];
            let f = |x: Option<FuncId>| x.map_or(0, func_addr);
            m.store(a, MTy::Ptr, f(info.drop)).map_err(err)?;
            m.store(a + 8, MTy::Ptr, f(info.trace)).map_err(err)?;
            m.store(a + 16, MTy::I64, u64::from(info.cyclic) | u64::from(info.shallow) << 1).map_err(err)?;
            m.store(a + 24, MTy::Ptr, f(info.close)).map_err(err)?;
            let parent = info.parent.map_or(0, |t| m.type_infos[t.0 as usize]);
            m.store(a + 32, MTy::Ptr, parent).map_err(err)?;
            for (k, e) in info.methods.iter().enumerate() {
                let v = match e {
                    dovy_mir::TableEntry::Func(f) => func_addr(*f),
                    dovy_mir::TableEntry::VTable(v) => m.vtables[v.0 as usize],
                };
                let at = a + 8 * (dovy_mir::TYPE_INFO_WORDS as u64 + k as u64);
                m.store(at, MTy::Ptr, v).map_err(err)?;
            }
        }
        Ok(m)
    }

    /// The lines of `runtime.stats()`, under the runtime's names: what the
    /// interpreter counts, one carrier, and how it runs the program. The
    /// blocks have no size classes here, so all are in the one of size 0.
    fn runtime_stats(&self) -> String {
        let c = &self.counted;
        let (started, finished, ready) = self.sched.counts();
        let start = START.get_or_init(std::time::SystemTime::now);
        let up = start.elapsed().map_or(0, |d| d.as_nanos() as u64);
        let mut out = format!(
            "build.version {}\nbuild.target {}\nbuild.profile dev\nbuild.backend interpreter\nclass 0 {} {}\nqueue {ready}",
            env!("CARGO_PKG_VERSION"),
            host_target(),
            c.allocated,
            c.freed
        );
        for (name, v) in [
            ("memory.allocatedBlocks", c.allocated),
            ("memory.allocatedBytes", c.allocated_bytes),
            ("memory.freedBlocks", c.freed),
            ("memory.freedBytes", c.freed_bytes),
            ("cycles.runs", c.cycle_runs),
            ("cycles.examined", c.cycles_examined),
            ("cycles.freed", c.cycles_freed),
            ("cycles.nanos", c.cycle_nanos),
            ("cycles.longestNanos", c.cycle_longest),
            ("fibers.started", started),
            ("fibers.finished", finished),
            ("scheduler.carriers", 1),
            ("scheduler.ready", ready),
            ("scheduler.switches", c.switches),
            ("locks.atomicRetries", c.atomic_retries),
            ("locks.conditionWaits", c.channel_waits + c.other_waits),
            ("locks.channelWaits", c.channel_waits),
            ("locks.otherWaits", c.other_waits),
            ("locks.taskWaits", c.task_waits),
            ("io.bytesRead", c.read),
            ("io.bytesWritten", c.written),
            // One thread at a time runs the program: the time since it
            // started stands for its processor time.
            ("process.userNanos", up),
            ("process.startWallNanos", WALL_START),
        ] {
            out.push_str(&format!("\n{name} {v}"));
        }
        out
    }

    // ------------------------------------------------------------ memory

    fn block(&mut self, size: usize, kind: Kind) -> u64 {
        let mut size = size;
        if kind == Kind::Heap {
            let limit = self.script.as_ref().map_or(0, |s| s.memory);
            if limit > 0 && self.heap + size > limit {
                self.over_memory = true;
                size = 0;
            }
            self.heap += size;
        }
        let block = Some(Block { bytes: vec![0; size], kind });
        let id = if self.freed.len() > QUARANTINE {
            let id = self.freed.pop_front().expect("a freed block") as usize;
            self.blocks[id] = block;
            id as u64
        } else {
            self.blocks.push(block);
            (self.blocks.len() - 1) as u64
        };
        if kind == Kind::Heap {
            self.live += 1;
            self.counted.allocated += 1;
            self.counted.allocated_bytes += size as u64;
        }
        addr(id, 0)
    }

    fn free(&mut self, a: u64) -> Result<(), Raise> {
        let id = (a >> 32) as usize;
        match self.blocks.get_mut(id) {
            Some(slot @ Some(_)) if a & 0xFFFF_FFFF == 0 => {
                if let Some(b) = slot.as_ref().filter(|b| b.kind == Kind::Heap) {
                    self.live -= 1;
                    self.heap = self.heap.saturating_sub(b.bytes.len());
                    self.counted.freed += 1;
                    self.counted.freed_bytes += b.bytes.len() as u64;
                }
                *slot = None;
                self.freed.push_back(id as u32);
                Ok(())
            }
            _ => fault(format!("freeing {a:#x}, which is not a live block")),
        }
    }

    fn bytes(&self, a: u64, n: usize) -> Result<&[u8], Raise> {
        let (id, off) = ((a >> 32) as usize, (a & 0xFFFF_FFFF) as usize);
        match self.blocks.get(id) {
            Some(Some(b)) if off + n <= b.bytes.len() => Ok(&b.bytes[off..off + n]),
            Some(Some(b)) => {
                fault(format!("reading {n} bytes at {a:#x}, past the end of a block of {}", b.bytes.len()))
            }
            _ if a == 0 => fault("reading through a null pointer"),
            _ => fault(format!("reading {a:#x}, which is not in a live block")),
        }
    }

    fn bytes_mut(&mut self, a: u64, n: usize) -> Result<&mut [u8], Raise> {
        let (id, off) = ((a >> 32) as usize, (a & 0xFFFF_FFFF) as usize);
        let len = match self.blocks.get(id) {
            Some(Some(b)) => b.bytes.len(),
            _ if a == 0 => return fault("writing through a null pointer"),
            _ => return fault(format!("writing {a:#x}, which is not in a live block")),
        };
        if off + n > len {
            return fault(format!("writing {n} bytes at {a:#x}, past the end of a block of {len}"));
        }
        match self.blocks.get_mut(id) {
            Some(Some(b)) => Ok(&mut b.bytes[off..off + n]),
            _ => unreachable!(),
        }
    }

    fn load(&self, a: u64, ty: MTy) -> Result<u64, Raise> {
        let n = size_of(ty);
        let b = self.bytes(a, n)?;
        let mut buf = [0u8; 8];
        buf[..n].copy_from_slice(b);
        Ok(u64::from_le_bytes(buf))
    }

    fn store(&mut self, a: u64, ty: MTy, v: u64) -> Result<(), Raise> {
        let n = size_of(ty);
        let bytes = v.to_le_bytes();
        self.bytes_mut(a, n)?.copy_from_slice(&bytes[..n]);
        Ok(())
    }

    fn copy(&mut self, dst: u64, src: u64, n: usize) -> Result<(), Raise> {
        let buf = self.bytes(src, n)?.to_vec();
        self.bytes_mut(dst, n)?.copy_from_slice(&buf);
        Ok(())
    }

    /// A string's bytes: `s` is the address of a `(pointer, length)` pair.
    fn str_bytes(&self, s: u64) -> Result<Vec<u8>, Raise> {
        let ptr = self.load(s, MTy::Ptr)?;
        let len = self.load(s + 8, MTy::I64)? as usize;
        if len == 0 {
            return Ok(Vec::new());
        }
        // An odd word holds the bytes itself, above its lowest one (2.3).
        if ptr & 1 == 1 {
            return Ok(ptr.to_le_bytes()[1..].iter().copied().take(len).collect());
        }
        Ok(self.bytes(ptr, len)?.to_vec())
    }

    /// A new string in a counted block, written to `out`.
    fn new_str(&mut self, out: u64, text: &[u8]) -> Result<(), Raise> {
        if text.is_empty() {
            self.store(out, MTy::Ptr, 0)?;
            self.store(out + 8, MTy::I64, 0)?;
            return Ok(());
        }
        let block = self.block(16 + text.len(), Kind::Heap);
        self.store(block, MTy::I64, 1 | ATOMIC)?;
        self.bytes_mut(block + 16, text.len())?.copy_from_slice(text);
        self.store(out, MTy::Ptr, block + 16)?;
        self.store(out + 8, MTy::I64, text.len() as u64)?;
        Ok(())
    }

    // ------------------------------------------------- reference counting

    fn count(&self, b: u64) -> Result<u64, Raise> {
        self.load(b, MTy::I64)
    }

    fn set_count(&mut self, b: u64, c: u64) -> Result<(), Raise> {
        self.store(b, MTy::I64, c)
    }

    fn info(&self, b: u64) -> Result<u64, Raise> {
        self.load(b + 8, MTy::Ptr)
    }

    fn retain(&mut self, b: u64) -> Result<(), Raise> {
        if b == 0 {
            return Ok(());
        }
        let c = self.count(b)?;
        if c & IMMORTAL != 0 {
            return Ok(());
        }
        if c & STRONG == 0 {
            self.out.stderr.extend_from_slice(
                b"failure: an object being destroyed was stored: its `close()` kept a reference to `self`\n",
            );
            return Err(Raise::Exit(FAILURE_STATUS));
        }
        let c = if c & ATOMIC != 0 { c + 1 } else { (c & !COLOR) + 1 };
        self.set_count(b, c)
    }

    /// Release the retired words, once no operation of a lock-free
    /// collection is under way and the fiber holds no lock: what they hold
    /// may take any in its `close()`.
    pub(crate) fn flush_retired(&mut self) -> Result<(), Raise> {
        while self.epoch_depth == 0 && self.sched.fibers[self.sched.cur].locks == 0 {
            let Some(b) = self.retired.pop() else { break };
            self.release(b)?;
        }
        Ok(())
    }

    fn release(&mut self, b: u64) -> Result<(), Raise> {
        if b == 0 {
            return Ok(());
        }
        let c = self.count(b)?;
        if c & IMMORTAL != 0 {
            return Ok(());
        }
        if c & STRONG == 0 {
            return fault(format!("releasing {b:#x}, whose count is already zero"));
        }
        let last = c & STRONG == 1;
        let mut n = c - 1;
        if last {
            n += WEAK_ONE;
        }
        self.set_count(b, n)?;
        if last {
            self.destroy(b)
        } else if c & ATOMIC == 0 {
            let info = self.info(b)?;
            if info != 0 && self.load(info + 16, MTy::I64)? & 1 != 0 {
                self.candidate(b)?;
            }
            Ok(())
        } else {
            Ok(())
        }
    }

    /// Destroy a block whose last strong reference went: close, release
    /// its contents, then give up the weak reference that kept it. Done
    /// depth first as a work list, like the runtime's; what dies in the body
    /// of a `close()` is destroyed there, by a list of its own.
    fn destroy(&mut self, b: u64) -> Result<(), Raise> {
        let from = self.dying.len();
        self.dying.push(b);
        if self.dying_busy {
            return Ok(());
        }
        self.dying_busy = true;
        let result = (|| {
            while self.dying.len() > from
                && let Some(b) = self.dying.pop()
            {
                self.destroy_one(b)?;
            }
            Ok(())
        })();
        self.dying_busy = false;
        result
    }

    fn destroy_one(&mut self, b: u64) -> Result<(), Raise> {
        let info = self.info(b)?;
        if info != 0 {
            let close = self.load(info + 24, MTy::Ptr)?;
            if close != 0 {
                // What `close()` itself lets go of does not fail with it.
                let failing = self.tasks_failing(false);
                self.shield(true)?;
                // As in the runtime: past 64, what dies there waits.
                if self.closing < 64 {
                    self.dying_busy = false;
                    self.closing += 1;
                    let closed = self.call_addr_c(close, &[b]);
                    self.closing -= 1;
                    self.dying_busy = true;
                    closed?;
                } else {
                    self.call_addr_c(close, &[b])?;
                }
                self.shield(false)?;
                self.tasks_failing(failing);
            }
            let drop = self.load(info, MTy::Ptr)?;
            if drop != 0 {
                let from = self.dying.len();
                // No work list: the interpreter's `release` finds its own.
                self.call_addr_c(drop, &[b, 0])?;
                // Fields were released last to first; the list pops its
                // last entry first: restore declaration order reversed.
                self.dying[from..].reverse();
            }
        }
        self.weak_release(b)
    }

    fn weak_retain(&mut self, b: u64) -> Result<(), Raise> {
        if b == 0 {
            return Ok(());
        }
        let c = self.count(b)?;
        if c & IMMORTAL != 0 {
            return Ok(());
        }
        self.set_count(b, c + WEAK_ONE)
    }

    fn weak_release(&mut self, b: u64) -> Result<(), Raise> {
        if b == 0 {
            return Ok(());
        }
        let c = self.count(b)?;
        if c & IMMORTAL != 0 {
            return Ok(());
        }
        let n = c - WEAK_ONE;
        self.set_count(b, n)?;
        if n & (STRONG | WEAK) == 0 {
            if self.failure_texts.contains_key(&b) {
                self.owned_failures.remove(&b);
                self.failure_texts.remove(&b);
            }
            self.free(b)?;
        }
        Ok(())
    }

    fn color(&self, b: u64) -> Result<u64, Raise> {
        Ok((self.count(b)? & COLOR) >> COLOR_SHIFT)
    }

    fn set_color(&mut self, b: u64, c: u64) -> Result<(), Raise> {
        let n = (self.count(b)? & !COLOR) | (c << COLOR_SHIFT);
        self.set_count(b, n)
    }

    fn strong(&self, b: u64) -> Result<u64, Raise> {
        Ok(self.count(b)? & STRONG)
    }

    fn adjust(&mut self, b: u64, d: i64) -> Result<(), Raise> {
        let n = self.count(b)?.wrapping_add_signed(d);
        self.set_count(b, n)
    }

    fn candidate(&mut self, b: u64) -> Result<(), Raise> {
        if self.cycles.collecting && self.color(b)? == WHITE {
            return Ok(());
        }
        self.set_color(b, PURPLE)?;
        let c = self.count(b)?;
        if c & BUFFERED == 0 {
            self.set_count(b, c | BUFFERED)?;
            self.weak_retain(b)?;
            self.cycles.roots.push(b);
            if self.cycles.roots.len() >= self.cycles.limit && !self.cycles.collecting {
                // The program goes on reading what it read before: no
                // `close()` may run here, which could change it.
                self.collect(false)?;
            }
        }
        Ok(())
    }

    /// The blocks `b` references, as its trace function lists them.
    fn children(&mut self, b: u64) -> Result<Vec<u64>, Raise> {
        let info = self.info(b)?;
        if info == 0 {
            return Ok(Vec::new());
        }
        let trace = self.load(info + 8, MTy::Ptr)?;
        if trace == 0 {
            return Ok(Vec::new());
        }
        let start = self.found.len();
        self.call_addr_c(trace, &[b, addr(VISITOR, 0)])?;
        Ok(self.found.split_off(start))
    }

    fn visit(&mut self, b: u64) -> Result<(), Raise> {
        if b != 0 && self.count(b)? & (IMMORTAL | ATOMIC) == 0 {
            self.found.push(b);
        }
        Ok(())
    }

    /// The runtime's synchronous trial deletion, step for step. The
    /// garbage cycles that hold an object to close are freed only when
    /// `closes`: otherwise they wait for a place where any code may run
    /// (chapter 10.12).
    pub(crate) fn collect(&mut self, closes: bool) -> Result<(), Raise> {
        if self.cycles.collecting {
            return Ok(());
        }
        if self.cycles.roots.is_empty() {
            self.cycles.waiting = false;
            return Ok(());
        }
        self.cycles.collecting = true;
        let begun = std::time::Instant::now();
        let mut roots = std::mem::take(&mut self.cycles.roots);
        let mut candidates = Vec::new();
        while let Some(b) = roots.pop() {
            if self.color(b)? == PURPLE && self.strong(b)? > 0 {
                candidates.push(b);
            } else {
                let c = self.count(b)?;
                self.set_count(b, c & !BUFFERED)?;
                self.weak_release(b)?;
            }
        }
        let mut marked = 0;
        for &c in &candidates {
            marked += self.mark_gray(c)?;
        }
        for &c in &candidates {
            self.scan(c)?;
        }
        let mut kept = Vec::new();
        if !closes {
            for &c in &candidates {
                if self.keep_closing(c)? {
                    self.weak_retain(c)?;
                    kept.push(c);
                }
            }
        }
        let garbage = if closes { WHITE } else { GRAY };
        for &c in &candidates {
            let n = self.count(c)? & !BUFFERED;
            self.set_count(c, n)?;
        }
        let mut white = Vec::new();
        for &c in &candidates {
            self.collect_garbage(c, garbage, &mut white)?;
        }
        self.free_white(&white)?;
        for &c in &candidates {
            self.weak_release(c)?;
        }
        self.cycles.waiting = !kept.is_empty();
        while let Some(b) = kept.pop() {
            let c = self.count(b)?;
            if c & STRONG > 0 && c & BUFFERED == 0 {
                // A candidate still.
                self.set_color(b, PURPLE)?;
                let c = self.count(b)?;
                self.set_count(b, c | BUFFERED)?;
                self.cycles.roots.push(b);
            } else {
                self.weak_release(b)?;
            }
        }
        self.cycles.limit = next_limit(self.cycles.limit, marked, white.len());
        if self.cycles.waiting {
            self.cycles.limit = self.cycles.limit.max(2 * self.cycles.roots.len());
        }
        let nanos = begun.elapsed().as_nanos() as u64;
        self.counted.cycle_runs += 1;
        self.counted.cycles_examined += candidates.len() as u64;
        self.counted.cycles_freed += white.len() as u64;
        self.counted.cycle_nanos += nanos;
        self.counted.cycle_longest = self.counted.cycle_longest.max(nanos);
        self.cycles.collecting = false;
        if self.cycles.roots.len() >= self.cycles.limit {
            self.collect(closes)?;
        }
        Ok(())
    }

    /// Whether `root` is garbage that reaches an object to close: then all
    /// it reaches gets its references back. What is garbage and reaches
    /// none ends gray.
    fn keep_closing(&mut self, root: u64) -> Result<bool, Raise> {
        let mut found = false;
        let mut stack = vec![root];
        while let Some(b) = stack.pop() {
            if found || self.color(b)? != WHITE {
                continue;
            }
            let info = self.info(b)?;
            found = info != 0 && self.load(info + 24, MTy::Ptr)? != 0;
            self.set_color(b, GRAY)?;
            let kids = self.children(b)?;
            stack.extend(kids);
        }
        if found {
            self.scan_black(root)?;
        }
        Ok(found)
    }

    fn mark_gray(&mut self, root: u64) -> Result<usize, Raise> {
        let mut marked = 0;
        let mut stack = vec![root];
        while let Some(b) = stack.pop() {
            if self.color(b)? == GRAY {
                continue;
            }
            self.set_color(b, GRAY)?;
            marked += 1;
            let kids = self.children(b)?;
            for &k in &kids {
                self.adjust(k, -1)?;
            }
            stack.extend(kids);
        }
        Ok(marked)
    }

    fn scan(&mut self, root: u64) -> Result<(), Raise> {
        let mut stack = vec![root];
        while let Some(b) = stack.pop() {
            if self.color(b)? != GRAY {
                continue;
            }
            if self.strong(b)? > 0 {
                self.scan_black(b)?;
            } else {
                self.set_color(b, WHITE)?;
                let kids = self.children(b)?;
                stack.extend(kids);
            }
        }
        Ok(())
    }

    fn scan_black(&mut self, root: u64) -> Result<(), Raise> {
        self.set_color(root, BLACK)?;
        let mut stack = vec![root];
        while let Some(b) = stack.pop() {
            let mut kids = self.children(b)?;
            while let Some(c) = kids.pop() {
                self.adjust(c, 1)?;
                if self.color(c)? != BLACK {
                    self.set_color(c, BLACK)?;
                    stack.push(c);
                }
            }
        }
        Ok(())
    }

    fn collect_garbage(&mut self, root: u64, garbage: u64, white: &mut Vec<u64>) -> Result<(), Raise> {
        let mut stack = vec![root];
        while let Some(b) = stack.pop() {
            if self.color(b)? != garbage || self.count(b)? & BUFFERED != 0 {
                continue;
            }
            self.set_color(b, BLACK)?;
            white.push(b);
            let kids = self.children(b)?;
            stack.extend(kids);
        }
        Ok(())
    }

    fn free_white(&mut self, white: &[u64]) -> Result<(), Raise> {
        for &b in white {
            self.set_color(b, WHITE)?;
            let mut kids = self.children(b)?;
            while let Some(c) = kids.pop() {
                self.adjust(c, 1)?;
            }
        }
        for &b in white {
            self.adjust(b, 1)?;
        }
        for &b in white {
            let info = self.info(b)?;
            if info != 0 {
                let close = self.load(info + 24, MTy::Ptr)?;
                if close != 0 {
                    self.shield(true)?;
                    self.call_addr_c(close, &[b])?;
                    self.shield(false)?;
                }
            }
        }
        for &b in white {
            let info = self.info(b)?;
            if info != 0 {
                let drop = self.load(info, MTy::Ptr)?;
                if drop != 0 {
                    self.call_addr_c(drop, &[b, 0])?;
                }
            }
            self.store(b + 8, MTy::Ptr, 0)?;
        }
        for &b in white {
            self.set_color(b, BLACK)?;
            self.release(b)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ calls

    /// Call a function of the C convention through its address, as the
    /// runtime does: drop, trace and close functions, and the visitor.
    fn call_addr_c(&mut self, f: u64, args: &[u64]) -> Result<Option<u64>, Raise> {
        if f >> 32 == VISITOR {
            self.visit(args[0])?;
            return Ok(None);
        }
        let id = self.func_of(f)?;
        // A drop function also takes the depth of the destruction, which
        // only the release backend uses: zero here.
        let n = self.p.functions[id.0 as usize].params.len();
        if n > args.len() {
            let mut all = args.to_vec();
            all.resize(n, 0);
            return self.call(id, &all, None);
        }
        self.call(id, args, None)
    }

    fn func_of(&self, f: u64) -> Result<FuncId, Raise> {
        let block = f >> 32;
        if f & 0xFFFF_FFFF != 0 || block < FUNC_BLOCKS || (block - FUNC_BLOCKS) as usize >= self.p.functions.len() {
            return fault(format!("calling {f:#x}, which is not the address of a function"));
        }
        Ok(FuncId((block - FUNC_BLOCKS) as u32))
    }

    /// Run function `id` with `args` (scalars, and addresses of aggregate
    /// arguments). `sret` is where an aggregate result goes.
    fn call(&mut self, id: FuncId, args: &[u64], sret: Option<u64>) -> Result<Option<u64>, Raise> {
        let f: &'p Function = &self.p.functions[id.0 as usize];
        if self.stack.len() > 100_000 {
            return unsupported("recursion deeper than 100000 calls");
        }
        if let Some(sr) = &self.script
            && self.stack.len() >= sr.depth
        {
            return Err(Raise::Error(Error::Limit("depth")));
        }
        let mut locals = Vec::with_capacity(f.locals.len());
        for ty in &f.locals {
            let n = self.p.size_of(*ty).max(1) as usize;
            locals.push(self.block(n, Kind::Frame));
        }
        let agg_ret = f.ret.is_some_and(MTy::is_agg) && f.abi == Abi::Dovy;
        let (sret, args) = if agg_ret {
            match (sret, args.split_first()) {
                (Some(s), _) => (Some(s), args),
                (None, Some((s, rest))) => (Some(*s), rest),
                (None, None) => return fault(format!("`{}` needs the address of its result", f.name)),
            }
        } else {
            (None, args)
        };
        if args.len() != f.params.len() {
            return fault(format!("`{}` takes {} arguments, given {}", f.name, f.params.len(), args.len()));
        }
        for (p, v) in f.params.iter().zip(args) {
            let ty = f.locals[p.0 as usize];
            let at = locals[p.0 as usize];
            if ty.is_agg() {
                self.copy(at, *v, self.p.size_of(ty) as usize)?;
            } else {
                self.store(at, ty, mask(*v, ty))?;
            }
        }
        self.stack.push(Frame { func: id, at: f.loc });
        let result = self.body(f, &locals, sret);
        self.stack.pop();
        for l in locals {
            self.free(l)?;
        }
        match result {
            Err(Raise::Failure(fail)) if f.abi == Abi::C => {
                // A failure that leaves a function the runtime called
                // ends the program, as `dovy_rt_uncaught` does.
                let text = self.failure_text_all(fail).map_err(Raise::Error)?;
                self.out.stderr.extend_from_slice(&text);
                Err(Raise::Exit(FAILURE_STATUS))
            }
            other => other,
        }
    }

    fn body(&mut self, f: &'p Function, locals: &[u64], sret: Option<u64>) -> Result<Option<u64>, Raise> {
        let mut block = 0usize;
        loop {
            let b = &f.blocks[block];
            let mut next = None;
            // A loop of blocks with no statements still counts.
            if b.stmts.is_empty() && self.script.is_some() {
                self.steps += 1;
                if self.steps & 1023 == 0
                    && let Some(d) = self.script.as_ref().and_then(|s| s.deadline)
                    && std::time::Instant::now() > d
                {
                    return Err(Raise::Error(Error::Limit("time")));
                }
            }
            for s in &b.stmts {
                self.steps += 1;
                if self.steps > self.limit {
                    return Err(Raise::Error(Error::TooLong));
                }
                if self.steps & 1023 == 0
                    && let Some(d) = self.script.as_ref().and_then(|s| s.deadline)
                    && std::time::Instant::now() > d
                {
                    return Err(Raise::Error(Error::Limit("time")));
                }
                if let Some(top) = self.stack.last_mut() {
                    top.at = s.loc;
                }
                let done = self.stmt(f, locals, s);
                if self.over_memory {
                    return Err(Raise::Error(Error::Limit("memory")));
                }
                match done {
                    Ok(()) => {}
                    Err(Raise::Failure(fail)) => match s.unwind {
                        Some(h) => {
                            self.handle(f, locals, fail)?;
                            next = Some(h.0 as usize);
                            break;
                        }
                        None => return Err(Raise::Failure(fail)),
                    },
                    Err(other) => return Err(other),
                }
            }
            if let Some(n) = next {
                block = n;
                continue;
            }
            if let Some(top) = self.stack.last_mut() {
                top.at = b.term_loc;
            }
            let raised = match &b.term {
                Terminator::Goto(t) => {
                    block = t.0 as usize;
                    continue;
                }
                Terminator::Branch { cond, then, els } => {
                    let c = self.operand(f, locals, cond)?;
                    block = if c & 0xFF != 0 { then.0 as usize } else { els.0 as usize };
                    continue;
                }
                Terminator::Return => {
                    return match (f.ret, f.ret_local) {
                        (Some(ty), Some(r)) if ty.is_agg() => {
                            let dst = sret.ok_or_else(|| {
                                Raise::Error(Error::Unsupported(format!(
                                    "`{}` returns an aggregate to C in registers",
                                    f.name
                                )))
                            })?;
                            self.copy(dst, locals[r.0 as usize], self.p.size_of(ty) as usize)?;
                            Ok(None)
                        }
                        (Some(ty), Some(r)) => Ok(Some(self.load(locals[r.0 as usize], ty)?)),
                        _ => Ok(None),
                    };
                }
                Terminator::Fail { message, site } => {
                    let m = self.operand(f, locals, message)?;
                    let text = self.str_bytes(m)?;
                    let site = self.p.data[site.0 as usize].clone();
                    self.new_failure(&text, Some(&site))?
                }
                Terminator::Trap { kind, site } => {
                    let site = self.p.data[site.0 as usize].clone();
                    self.new_failure(trap_message(*kind), Some(&site))?
                }
                Terminator::Unreachable => return fault(format!("`{}` reached an unreachable block", f.name)),
            };
            match b.unwind {
                Some(h) => {
                    self.handle(f, locals, raised)?;
                    block = h.0 as usize;
                }
                None => return Err(Raise::Failure(raised)),
            }
        }
    }

    /// A handler finds the failure in the function's `exn` local.
    fn handle(&mut self, f: &Function, locals: &[u64], failure: u64) -> Result<(), Raise> {
        let exn =
            f.exn.ok_or_else(|| Raise::Error(Error::Fault(format!("`{}` has a handler but no `exn`", f.name))))?;
        self.store(locals[exn.0 as usize], MTy::Ptr, failure)
    }

    fn place_addr(&self, locals: &[u64], p: &Place) -> Result<u64, Raise> {
        let base = match p.base {
            Base::Local(l) => locals[l.0 as usize],
            Base::Deref(l) => self.load(locals[l.0 as usize], MTy::Ptr)?,
        };
        Ok(base.wrapping_add(u64::from(p.offset)))
    }

    fn operand(&mut self, _f: &Function, locals: &[u64], o: &Operand) -> Result<u64, Raise> {
        Ok(match o {
            Operand::Copy(p) => {
                let a = self.place_addr(locals, p)?;
                self.load(a, p.ty)?
            }
            Operand::Addr(p) => self.place_addr(locals, p)?,
            Operand::Const(c) => match *c {
                Const::Int(v, ty) => mask(v as u64, ty),
                Const::F32(x) => u64::from(x.to_bits()),
                Const::F64(x) => x.to_bits(),
                Const::Data(d) => self.data[d.0 as usize],
                Const::DataAt(d, off) => self.data[d.0 as usize] + u64::from(off),
                Const::VTable(v) => self.vtables[v.0 as usize],
                Const::FuncAddr(g) => func_addr(g),
                Const::ForeignAddr(_) => return unsupported("C functions"),
                Const::TypeInfo(t) => self.type_infos[t.0 as usize],
                Const::Global(i) => self.globals[i as usize],
            },
        })
    }

    fn stmt(&mut self, f: &'p Function, locals: &[u64], s: &Statement) -> Result<(), Raise> {
        // A vector is worked on lane by lane, in lane order.
        if let Some(lanes) = dovy_mir::vector::lanes(&s.kind) {
            for kind in lanes {
                self.stmt(f, locals, &Statement { kind, ..s.clone() })?;
            }
            return Ok(());
        }
        match &s.kind {
            Stmt::Assign(place, rv) => {
                let v = self.rvalue(f, locals, rv)?;
                let a = self.place_addr(locals, place)?;
                self.store(a, place.ty, mask(v, place.ty))
            }
            Stmt::Copy { dst, src } => {
                let (d, s) = (self.place_addr(locals, dst)?, self.place_addr(locals, src)?);
                self.copy(d, s, self.p.size_of(dst.ty) as usize)
            }
            Stmt::Call { dest, callee, args } => {
                let mut values = Vec::with_capacity(args.len());
                for a in args {
                    values.push(self.operand(f, locals, a)?);
                }
                let dest_addr = match dest {
                    Some(d) => Some((self.place_addr(locals, d)?, d.ty)),
                    None => None,
                };
                let result = match callee {
                    Callee::Func(g) => {
                        let sret = dest_addr.filter(|(_, ty)| ty.is_agg()).map(|(a, _)| a);
                        self.call(*g, &values, sret)?
                    }
                    Callee::Indirect(p) | Callee::IndirectC(p) => {
                        let a = self.place_addr(locals, p)?;
                        let target = self.load(a, MTy::Ptr)?;
                        if target >> 32 == VISITOR {
                            self.visit(values[0])?;
                            None
                        } else {
                            let g = self.func_of(target)?;
                            let sret = dest_addr.filter(|(_, ty)| ty.is_agg()).map(|(a, _)| a);
                            self.call(g, &values, sret)?
                        }
                    }
                    Callee::Runtime(r) => self.runtime(*r, &values)?,
                    // The C math library's functions the prelude declares
                    // (14.4): computed here as a compiled program would.
                    // The runtime's worker count, which `tensor` and `ml`
                    // split work by (their results do not depend on it):
                    // the interpreter runs one carrier.
                    Callee::Foreign(id) if self.p.foreigns[id.0 as usize].symbol == "dovy_rt_worker_count" => Some(1),
                    // `DOVY_TENSOR_PROFILE` is for compiled programs.
                    Callee::Foreign(id) if self.p.foreigns[id.0 as usize].symbol == "dovy_rt_profile_on" => Some(0),
                    // The kernel of a `@Fused` function (27.6) is not
                    // linked here: the function runs its loop.
                    Callee::Foreign(id)
                        if {
                            let s = &self.p.foreigns[id.0 as usize].symbol;
                            s.starts_with("dovy_fused_") && s.ends_with("_ready")
                        } =>
                    {
                        Some(0)
                    }
                    Callee::Foreign(id) => {
                        let c = &self.p.foreigns[id.0 as usize];
                        let float = |t: MTy| matches!(t, MTy::F64 | MTy::F32);
                        let wide = c.ret.is_some_and(|(t, _)| t == MTy::F64);
                        let fits = c.ret.is_some_and(|(t, _)| float(t)) && c.params.iter().all(|(t, _)| float(*t));
                        let xs: Vec<f64> = values
                            .iter()
                            .map(|v| if wide { f64::from_bits(*v) } else { f64::from(f32::from_bits(*v as u32)) })
                            .collect();
                        match dovy_hir::libm::call(&c.symbol, &xs).filter(|_| fits) {
                            Some(r) if wide => Some(r.to_bits()),
                            Some(r) => Some(u64::from((r as f32).to_bits())),
                            None => return unsupported("C functions"),
                        }
                    }
                    Callee::ForeignPtr(..) => return unsupported("C functions"),
                };
                if let (Some((a, ty)), Some(v)) = (dest_addr, result)
                    && !ty.is_agg()
                {
                    self.store(a, ty, mask(v, ty))?;
                }
                Ok(())
            }
        }
    }

    fn rvalue(&mut self, f: &Function, locals: &[u64], rv: &Rvalue) -> Result<u64, Raise> {
        match rv {
            Rvalue::Use(o) => self.operand(f, locals, o),
            Rvalue::Splat(_) => unreachable!("vectors are written out lane by lane"),
            Rvalue::Bin(op, num, a, b, site) => {
                let (a, b) = (self.operand(f, locals, a)?, self.operand(f, locals, b)?);
                match binary(*op, *num, a, b) {
                    Ok(v) => Ok(v),
                    Err(kind) => {
                        let site = self.p.data[site.0 as usize].clone();
                        Err(Raise::Failure(self.new_failure(trap_message(kind), Some(&site))?))
                    }
                }
            }
            Rvalue::Offset(a, b, k) => {
                let (a, b) = (self.operand(f, locals, a)?, self.operand(f, locals, b)?);
                Ok(a.wrapping_add(b.wrapping_mul(u64::from(*k))))
            }
            Rvalue::Select(_, c, a, b) => {
                let c = self.operand(f, locals, c)?;
                let (a, b) = (self.operand(f, locals, a)?, self.operand(f, locals, b)?);
                Ok(if c & 0xff != 0 { a } else { b })
            }
            Rvalue::Fma(num, a, b, c) => {
                let (a, b, c) = (self.operand(f, locals, a)?, self.operand(f, locals, b)?, self.operand(f, locals, c)?);
                Ok(match num {
                    Num::Float { bits: 32 } => {
                        let x = |v: u64| f32::from_bits(v as u32);
                        u64::from(x(a).mul_add(x(b), x(c)).to_bits())
                    }
                    Num::Float { .. } => f64::from_bits(a).mul_add(f64::from_bits(b), f64::from_bits(c)).to_bits(),
                    _ => unreachable!("fma on floats only"),
                })
            }
            Rvalue::Un(op, num, a, site) => {
                let a = self.operand(f, locals, a)?;
                match (op, num) {
                    (_, Num::Half { .. }) => unreachable!("halves are written out in lowering"),
                    (UnOp::Neg, Num::Float { bits: 32 }) => Ok(u64::from((-f32::from_bits(a as u32)).to_bits())),
                    (UnOp::Neg, Num::Float { .. }) => Ok((-f64::from_bits(a)).to_bits()),
                    (UnOp::Neg, Num::Int { bits, signed }) => {
                        let x = sext(a, *bits);
                        if *signed && x == int_min(*bits) {
                            let site = self.p.data[site.0 as usize].clone();
                            return Err(Raise::Failure(
                                self.new_failure(trap_message(TrapKind::Overflow), Some(&site))?,
                            ));
                        }
                        Ok(trunc(x.wrapping_neg() as u64, *bits))
                    }
                    (UnOp::Not, n) => Ok(trunc(!a, bits_of(*n))),
                    (UnOp::Sqrt, Num::Float { bits: 32 }) => Ok(u64::from(f32::from_bits(a as u32).sqrt().to_bits())),
                    (UnOp::Sqrt, _) => Ok(f64::from_bits(a).sqrt().to_bits()),
                }
            }
            Rvalue::Cast { from, to, value, site } => {
                let v = self.operand(f, locals, value)?;
                match cast(*from, *to, v) {
                    Some(r) => Ok(r),
                    None => {
                        let site = self.p.data[site.0 as usize].clone();
                        Err(Raise::Failure(self.new_failure(trap_message(TrapKind::LossyConversion), Some(&site))?))
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------- failures

    /// A failure block: `failure: message`, a line break, and the stack
    /// trace from the current calls, as the runtime writes it.
    fn new_failure(&mut self, message: &[u8], site: Option<&[u8]>) -> Result<u64, Raise> {
        let mut text = b"failure: ".to_vec();
        text.extend_from_slice(message);
        text.push(b'\n');
        if let Some(site) = site {
            self.trace(site, &mut text);
        }
        self.failure(text, message.len())
    }

    fn failure(&mut self, text: Vec<u8>, message_len: usize) -> Result<u64, Raise> {
        // The layout of the runtime's `Failure`: header, text pointer,
        // length, message length, cancellation. The text lives outside the
        // counted heap, here beside the block.
        let b = self.block(48, Kind::Heap);
        self.store(b, MTy::I64, 1 | ATOMIC)?;
        self.store(b + 8, MTy::Ptr, 0)?;
        self.store(b + 24, MTy::I64, text.len() as u64)?;
        self.store(b + 32, MTy::I64, message_len as u64)?;
        self.failure_texts.insert(b, text);
        Ok(b)
    }

    /// Attach a sibling's later failure `second` to `first`, as a line
    /// with its message (chapter 11.3).
    fn attach_failure(&mut self, first: u64, second: u64) -> Result<(), Raise> {
        let text = self.failure_text_all(second).map_err(Raise::Error)?;
        let len = self.load(second + 32, MTy::I64)? as usize;
        let message = text[9..(9 + len).min(text.len())].to_vec();
        let t = self.failure_texts.get_mut(&first).ok_or_else(|| Raise::Error(Error::Fault("not a failure".into())))?;
        t.extend_from_slice(b"also failed in a sibling task: ");
        t.extend_from_slice(&message);
        t.push(b'\n');
        let n = t.len() as u64;
        self.store(first + 24, MTy::I64, n)?;
        self.owned_failures.insert(second);
        Ok(())
    }

    fn failure_text_all(&self, f: u64) -> Result<Vec<u8>, Error> {
        self.failure_texts.get(&f).cloned().ok_or_else(|| Error::Fault(format!("{f:#x} is not a failure")))
    }

    fn trace(&self, site: &[u8], out: &mut Vec<u8>) {
        let mut frames: Vec<(String, Option<(String, u32)>)> = Vec::new();
        let mut more = false;
        for (i, fr) in self.stack.iter().rev().enumerate() {
            if frames.len() >= MAX_FRAMES {
                more = true;
                break;
            }
            // Glue the runtime calls has no name, so traces leave it out.
            let func = &self.p.functions[fr.func.0 as usize];
            let name = if func.abi == Abi::C { String::new() } else { func.name.clone() };
            if i == 0 {
                frames.push((name, None));
            } else {
                let file = self.p.files.get(fr.at.file as usize).map_or(String::new(), |f| f.display.clone());
                frames.push((name, Some((file, fr.at.line))));
            }
        }
        let in_prelude = |f: &(String, Option<(String, u32)>)| match &f.1 {
            None => site.starts_with(PRELUDE.as_bytes()),
            Some((file, _)) => file == PRELUDE,
        };
        let mut shown: Vec<&(String, Option<(String, u32)>)> =
            frames.iter().filter(|f| !in_prelude(f) && !f.0.is_empty()).collect();
        if shown.is_empty() && !frames.is_empty() {
            shown.push(&frames[0]);
        }
        let width = shown.iter().map(|f| f.0.len()).max().unwrap_or(0);
        for (name, at) in shown {
            out.extend_from_slice(b"  at ");
            out.extend_from_slice(name.as_bytes());
            out.extend(std::iter::repeat_n(b' ', width + 2 - name.len()));
            match at {
                None => out.extend_from_slice(site),
                Some((file, line)) => out.extend_from_slice(format!("{file}:{line}").as_bytes()),
            }
            out.push(b'\n');
        }
        if more {
            out.extend_from_slice(b"  ... more frames\n");
        }
    }

    fn body_of_failure(&self, f: u64) -> Result<Vec<u8>, Raise> {
        let text = self.failure_text_all(f).map_err(Raise::Error)?;
        Ok(text.strip_prefix(b"failure: ".as_slice()).unwrap_or(&text).to_vec())
    }

    // ----------------------------------------------------------- runtime

    fn runtime(&mut self, r: RuntimeFn, a: &[u64]) -> Result<Option<u64>, Raise> {
        use RuntimeFn as R;
        let arg = |i: usize| -> Result<u64, Raise> {
            a.get(i).copied().ok_or_else(|| Raise::Error(Error::Fault(format!("{r:?} without argument {i}"))))
        };
        Ok(match r {
            // A C call: the interpreter has one stack, so the thunk runs
            // on it.
            R::FfiCall | R::FfiRecorded => {
                let thunk = self.func_of(arg(0)?)?;
                self.call(thunk, &[arg(1)?], None)?;
                None
            }
            R::Print => {
                let mut t = self.str_bytes(arg(0)?)?;
                if let Some(sr) = &self.script {
                    if let Some(rest) = t.strip_prefix(sr.marker.as_slice()) {
                        let host = sr.host.clone();
                        let mut answer = host(rest);
                        answer.push(b'\n');
                        self.stdin.extend_from_slice(&answer);
                        return Ok(None);
                    }
                    if self.out.stdout.len() + t.len() + 1 > sr.output {
                        return Err(Raise::Error(Error::Limit("output")));
                    }
                }
                t.push(b'\n');
                self.out.stdout.extend_from_slice(&t);
                None
            }
            R::PrintError => {
                let mut t = self.str_bytes(arg(0)?)?;
                t.push(b'\n');
                self.out.stderr.extend_from_slice(&t);
                None
            }
            R::Concat | R::ConcatGrow | R::Concat3 | R::Concat4 | R::ConcatGrow4 => {
                let mut t = Vec::new();
                let parts = match r {
                    R::Concat | R::ConcatGrow => 2,
                    R::Concat3 => 3,
                    _ => 4,
                };
                for part in 1..=parts {
                    t.extend(self.str_bytes(arg(part)?)?);
                }
                self.new_str(arg(0)?, &t)?;
                None
            }
            R::FmtI64 => self.fmt(arg(0)?, (arg(1)? as i64).to_string())?,
            R::FmtU64 => self.fmt(arg(0)?, arg(1)?.to_string())?,
            // As the runtime does: the text in the caller's room, behind an
            // immortal header, so that nothing is allocated, and the MIR,
            // which never releases it, leaks nothing.
            R::FmtI64In => self.fmt_in(arg(0)?, (arg(1)? as i64).to_string(), arg(2)?)?,
            R::FmtU64In => self.fmt_in(arg(0)?, arg(1)?.to_string(), arg(2)?)?,
            R::FmtHex => self.fmt(arg(0)?, format!("{:x}", arg(1)?))?,
            R::FmtF64 => self.fmt(arg(0)?, f64::from_bits(arg(1)?).to_string())?,
            R::FmtF32 => self.fmt(arg(0)?, f32::from_bits(arg(1)? as u32).to_string())?,
            R::FmtF16 | R::FmtBf16 => {
                let brain = matches!(r, R::FmtBf16);
                self.fmt(arg(0)?, dovy_hir::half::shortest(arg(1)? as u16, brain).to_string())?
            }
            R::F16ToF32 | R::Bf16ToF32 => {
                Some(u64::from(dovy_hir::half::widen(arg(0)? as u16, matches!(r, R::Bf16ToF32)).to_bits()))
            }
            R::F32ToF16 | R::F32ToBf16 => Some(u64::from(dovy_hir::half::round(
                f64::from(f32::from_bits(arg(0)? as u32)),
                matches!(r, R::F32ToBf16),
            ))),
            R::F64ToF16 | R::F64ToBf16 => {
                Some(u64::from(dovy_hir::half::round(f64::from_bits(arg(0)?), matches!(r, R::F64ToBf16))))
            }
            R::FmtBool => self.fmt(arg(0)?, (arg(1)? & 0xFF != 0).to_string())?,
            R::FmtChar => {
                let c = char::from_u32(arg(1)? as u32).unwrap_or(char::REPLACEMENT_CHARACTER);
                self.fmt(arg(0)?, c.to_string())?
            }
            R::StrEq => Some(u64::from(self.str_bytes(arg(0)?)? == self.str_bytes(arg(1)?)?)),
            R::StrCmp => Some(match self.str_bytes(arg(0)?)?.cmp(&self.str_bytes(arg(1)?)?) {
                std::cmp::Ordering::Less => u64::from(u32::MAX),
                std::cmp::Ordering::Equal => 0,
                std::cmp::Ordering::Greater => 1,
            }),
            R::StrSlice => {
                let t = self.str_bytes(arg(1)?)?;
                let (a, b) = (arg(2)? as usize, arg(3)? as usize);
                if a > b || b > t.len() {
                    return fault(format!("slice {a}..{b} of a string of {} bytes", t.len()));
                }
                self.new_str(arg(0)?, &t[a..b])?;
                None
            }
            R::StrFind => {
                let (hay, needle) = (self.str_bytes(arg(0)?)?, self.str_bytes(arg(1)?)?);
                let from = (arg(2)? as i64).max(0) as usize;
                let found = if from > hay.len() {
                    None
                } else if needle.is_empty() {
                    Some(from)
                } else {
                    hay[from..].windows(needle.len()).position(|w| w == needle).map(|k| k + from)
                };
                Some(found.map_or(u64::MAX, |k| k as u64))
            }
            R::StrToFloat => {
                let t = self.str_bytes(arg(0)?)?;
                let v = std::str::from_utf8(&t).ok().and_then(|t| t.parse::<f64>().ok());
                Some(v.unwrap_or(f64::NAN).to_bits())
            }
            R::StrAsciiState => {
                let t = self.str_bytes(arg(0)?)?;
                let which = arg(1)? as i64;
                if !(0..16).contains(&which) {
                    // Where a run of bytes ends (`String.__asciiState`).
                    let from = (if which < 0 { -1 - which } else { which - 16 } as usize).min(t.len());
                    let inside = |b: &u8| match which {
                        0.. => (0x20..0x7F).contains(b),
                        _ => b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(b),
                    };
                    let end = t[from..].iter().position(|b| !inside(b)).map_or(t.len(), |k| from + k);
                    return Ok(Some(end as u64));
                }
                let upper = which == 0;
                let changes = |b: &u8| if upper { b.is_ascii_lowercase() } else { b.is_ascii_uppercase() };
                Some(if !t.is_ascii() {
                    0
                } else if t.iter().any(changes) {
                    1
                } else {
                    2
                })
            }
            R::Rehash => {
                let (table, old) = (arg(0)?, arg(1)?);
                if table != 0 && old != 0 {
                    let size = self.load(table + 16, MTy::I64)?;
                    let n = self.load(old + 16, MTy::I64)?;
                    for e in 0..n {
                        let s = self.load(old + 32 + 8 * e, MTy::I64)?;
                        if (s as i64) >= 0 || size == 0 {
                            continue;
                        }
                        let bits = (s >> 33) & 0x3fff_ffff;
                        let mut i = (bits * size) >> 30;
                        for _ in 0..size {
                            if self.load(table + 32 + 8 * i, MTy::I64)? == 0 {
                                self.store(table + 32 + 8 * i, MTy::I64, s)?;
                                break;
                            }
                            i = (i + 1) & (size - 1);
                        }
                    }
                }
                None
            }
            R::StrCuts => {
                let (hay, needle) = (self.str_bytes(arg(0)?)?, self.str_bytes(arg(1)?)?);
                Some(pieces(&hay, &needle).len() as u64 - 1)
            }
            R::StrHasAt => {
                let (s, part) = (self.str_bytes(arg(0)?)?, self.str_bytes(arg(1)?)?);
                let from = usize::try_from(arg(2)? as i64).ok();
                Some(u64::from(from.and_then(|at| s.get(at..)).is_some_and(|s| s.starts_with(&part))))
            }
            R::StrJoin => {
                let (block, between) = (arg(1)?, self.str_bytes(arg(2)?)?);
                let n = if block == 0 { 0 } else { self.load(block + 16, MTy::I64)? };
                let mut text = Vec::new();
                for i in 0..n {
                    if i > 0 {
                        text.extend_from_slice(&between);
                    }
                    text.extend_from_slice(&self.str_bytes(block + 32 + 16 * i)?);
                }
                self.new_str(arg(0)?, &text)?;
                None
            }
            R::SplitInto => {
                let block = arg(0)?;
                let (hay, needle) = (self.str_bytes(arg(1)?)?, self.str_bytes(arg(2)?)?);
                let mut found = 0;
                if block != 0 {
                    let mut n = self.load(block + 16, MTy::I64)?;
                    let room = self.load(block + 24, MTy::I64)?;
                    for (a, b) in pieces(&hay, &needle) {
                        if found == n && n < room {
                            self.new_str(block + 32 + 16 * n, &hay[a..b])?;
                            n += 1;
                        }
                        found += 1;
                    }
                    self.store(block + 16, MTy::I64, n)?;
                }
                Some(found)
            }
            R::OrderStrs => {
                let (order, keys) = (arg(0)?, arg(1)?);
                if order != 0 && keys != 0 {
                    let n = self.load(order + 16, MTy::I64)?.min(self.load(keys + 16, MTy::I64)?);
                    let mut items = Vec::new();
                    for i in 0..n {
                        items.push((self.str_bytes(keys + 32 + 16 * i)?, i));
                    }
                    items.sort();
                    for (at, (_, i)) in items.into_iter().enumerate() {
                        self.store(order + 32 + 8 * at as u64, MTy::I64, i)?;
                    }
                }
                None
            }
            R::Crc32c => {
                let (block, seed) = (arg(0)?, arg(1)?);
                let mut c = !(seed as u32);
                if block != 0 {
                    let n = self.load(block + 16, MTy::I64)?;
                    for k in 0..n {
                        c ^= (self.load(block + 32 + k, MTy::I8)? & 0xFF) as u32;
                        for _ in 0..8 {
                            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
                        }
                    }
                }
                Some((!c) as u64)
            }
            R::ReadBytes => {
                let (block, at, size) = (arg(0)?, arg(1)?, arg(2)? as i64);
                let n = size.unsigned_abs();
                let mut v: u64 = 0;
                if block != 0 {
                    for k in 0..n {
                        let i = if size > 0 { n - 1 - k } else { k };
                        v = (v << 8) | self.load(block + 32 + at + i, MTy::I8)? & 0xFF;
                    }
                }
                Some(v)
            }
            R::AddBytes => {
                let (out, v, size) = (arg(0)?, arg(1)?, arg(2)? as i64);
                let n = size.unsigned_abs();
                if out != 0 && n > 0 {
                    let len = self.load(out + 16, MTy::I64)?;
                    for k in 0..n {
                        let i = if size > 0 { k } else { n - 1 - k };
                        self.store(out + 32 + len + k, MTy::I8, (v >> (8 * i)) & 0xFF)?;
                    }
                    self.store(out + 16, MTy::I64, len + n)?;
                }
                None
            }
            R::AppendWords => {
                let (out, src, at, count) = (arg(0)?, arg(1)?, arg(2)?, arg(3)?);
                if out != 0 && src != 0 && count > 0 {
                    let len = self.load(out + 16, MTy::I64)?;
                    for k in 0..count {
                        let mut v: u64 = 0;
                        for i in (0..8).rev() {
                            v = (v << 8) | (self.load(src + 32 + at + 8 * k + i, MTy::I8)? & 0xFF);
                        }
                        self.store(out + 32 + 8 * (len + k), MTy::I64, v)?;
                    }
                    self.store(out + 16, MTy::I64, len + count)?;
                }
                None
            }
            R::AppendBytes => {
                let (out, src, from, until) = (arg(0)?, arg(1)?, arg(2)?, arg(3)?);
                if out != 0 && src != 0 && until > from {
                    let len = self.load(out + 16, MTy::I64)?;
                    for k in 0..(until - from) {
                        let b = self.load(src + 32 + from + k, MTy::I8)?;
                        self.store(out + 32 + len + k, MTy::I8, b)?;
                    }
                    self.store(out + 16, MTy::I64, len + (until - from))?;
                }
                None
            }
            R::AppendText => {
                let (slot, from, until) = (arg(0)?, arg(2)?, arg(3)?);
                let bytes = self.str_bytes(arg(1)?)?;
                let part = bytes.get(from as usize..until as usize).map(<[u8]>::to_vec);
                let Some(part) = part else { return fault("a part beyond its text".to_string()) };
                self.list_reserve(slot, 1 << 63 | 1, part.len() as u64, 0, 0)?;
                let out = self.load(slot, MTy::Ptr)?;
                if out != 0 {
                    let len = self.load(out + 16, MTy::I64)?;
                    for (k, b) in part.iter().enumerate() {
                        self.store(out + 32 + len + k as u64, MTy::I8, u64::from(*b))?;
                    }
                    self.store(out + 16, MTy::I64, len + part.len() as u64)?;
                }
                None
            }
            R::TakeText => {
                let slot = arg(1)?;
                let block = self.load(slot, MTy::Ptr)?;
                let mut t = Vec::new();
                if block != 0 {
                    let n = self.load(block + 16, MTy::I64)?;
                    for k in 0..n {
                        t.push(self.load(block + 32 + k, MTy::I8)? as u8);
                    }
                    // The list has no block from now on, as in the runtime.
                    self.store(slot, MTy::Ptr, 0)?;
                    self.release(block)?;
                }
                self.new_str(arg(0)?, &t)?;
                None
            }
            R::AppendInt => {
                let slot = arg(0)?;
                let digits = (arg(1)? as i64).to_string();
                self.list_reserve(slot, 1 << 63 | 1, digits.len() as u64, 0, 0)?;
                let out = self.load(slot, MTy::Ptr)?;
                let len = self.load(out + 16, MTy::I64)?;
                for (k, b) in digits.bytes().enumerate() {
                    self.store(out + 32 + len + k as u64, MTy::I8, u64::from(b))?;
                }
                self.store(out + 16, MTy::I64, len + digits.len() as u64)?;
                None
            }
            R::CompareBytes => {
                let mut sides = Vec::new();
                for i in 0..2 {
                    let block = arg(i)?;
                    let mut bytes = Vec::new();
                    if block != 0 {
                        let n = self.load(block + 16, MTy::I64)?;
                        for j in 0..n {
                            bytes.push(self.load(block + 32 + j, MTy::I8)? as u8);
                        }
                    }
                    sides.push(bytes);
                }
                Some(match sides[0].cmp(&sides[1]) {
                    std::cmp::Ordering::Less => u64::MAX,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                })
            }
            R::SortStrs => {
                let block = arg(0)?;
                if block != 0 {
                    let n = self.load(block + 16, MTy::I64)?;
                    let mut items = Vec::new();
                    for i in 0..n {
                        let at = block + 32 + 16 * i;
                        items.push((self.str_bytes(at)?, self.load(at, MTy::Ptr)?, self.load(at + 8, MTy::I64)?));
                    }
                    items.sort_by(|a, b| a.0.cmp(&b.0));
                    for (i, (_, ptr, len)) in items.into_iter().enumerate() {
                        let at = block + 32 + 16 * i as u64;
                        self.store(at, MTy::Ptr, ptr)?;
                        self.store(at + 8, MTy::I64, len)?;
                    }
                }
                None
            }
            R::StrAsciiCase => {
                let mut t = self.str_bytes(arg(1)?)?;
                if arg(2)? == 0 {
                    t.make_ascii_uppercase();
                } else {
                    t.make_ascii_lowercase();
                }
                self.new_str(arg(0)?, &t)?;
                None
            }
            R::StrFromBytes => {
                let n = arg(2)? as usize;
                let t = if n == 0 { Vec::new() } else { self.bytes(arg(1)?, n)?.to_vec() };
                self.new_str(arg(0)?, &t)?;
                None
            }
            R::CopyBytes => {
                let n = arg(2)? as usize;
                if n > 0 {
                    let t = self.bytes(arg(1)?, n)?.to_vec();
                    self.bytes_mut(arg(0)?, n)?.copy_from_slice(&t);
                }
                None
            }
            R::QuoteBytes => {
                let n = arg(2)? as usize;
                let from = if n > 0 { self.bytes(arg(1)?, n)?.to_vec() } else { Vec::new() };
                let plain = from.iter().take_while(|b| **b >= b' ' && **b != b'"' && **b != b'\\').count();
                let mut text = vec![b'"'];
                text.extend_from_slice(&from[..plain]);
                if plain == n {
                    text.push(b'"');
                }
                self.bytes_mut(arg(0)?, text.len())?.copy_from_slice(&text);
                Some(text.len() as u64)
            }
            R::IntBytes => {
                let text = (arg(1)? as i64).to_string();
                self.bytes_mut(arg(0)?, text.len())?.copy_from_slice(text.as_bytes());
                Some(text.len() as u64)
            }
            R::TurnBytes => {
                let (n, by) = (arg(1)? as usize, arg(2)? as i64);
                if n > 0 {
                    let bytes = self.bytes_mut(arg(0)?, n)?;
                    let k = by.unsigned_abs() as usize;
                    if by < 0 { bytes.rotate_left(k) } else { bytes.rotate_right(k) }
                }
                None
            }
            R::StrCount => Some(self.str_bytes(arg(0)?)?.iter().filter(|b| (**b as i8) >= -0x40).count() as u64),
            R::Alloc => Some(self.block(arg(0)?.max(1) as usize, Kind::Heap)),
            R::RemF64 => Some((f64::from_bits(arg(0)?) % f64::from_bits(arg(1)?)).to_bits()),
            R::RemF32 => Some(u64::from((f32::from_bits(arg(0)? as u32) % f32::from_bits(arg(1)? as u32)).to_bits())),
            R::Retain => {
                self.retain(arg(0)?)?;
                None
            }
            // The work list a drop function passes on is the runtime's; the
            // interpreter keeps its own.
            R::Release | R::ReleaseInto | R::ReleaseExact => {
                self.release(arg(0)?)?;
                None
            }
            // It frees a block when its drop function returns.
            R::FreeEarly => None,
            R::RetainStr => {
                let p = arg(0)?;
                if p != 0 && p & 1 == 0 {
                    self.retain(p - 16)?;
                }
                None
            }
            R::ReleaseStr => {
                let p = arg(0)?;
                if p != 0 && p & 1 == 0 {
                    self.release(p - 16)?;
                }
                None
            }
            R::RetainDyn | R::ReleaseDyn => {
                let (data, table) = (arg(0)?, arg(1)?);
                if table != 0 {
                    let off = self.load(table + 8, MTy::I64)?;
                    if r == R::RetainDyn {
                        self.retain(data - off)?;
                    } else {
                        self.release(data - off)?;
                    }
                }
                None
            }
            R::ListReserve => {
                self.list_reserve(arg(0)?, arg(1)?, arg(2)?, arg(3)?, arg(4)?)?;
                None
            }
            R::HashMix => Some(hash_mix(arg(0)?, arg(1)?)),
            // A hint, with nothing to fetch ahead here.
            R::Prefetch => None,
            R::HashStr => {
                let bytes = self.str_bytes(arg(0)?)?;
                let k = hash_keys();
                Some(hash_bytes(&bytes, [k[3], k[0], k[1], k[2]]))
            }
            R::HashSeed => Some(hash_keys()[0]),
            R::HashFinish => {
                let k = hash_keys();
                let m = arg(0)?.wrapping_mul(k[1]).wrapping_add(k[2]);
                Some(m ^ (m >> 32))
            }
            R::HashF64 => {
                let x = f64::from_bits(arg(0)?);
                Some(if x == 0.0 { 0 } else { x.to_bits() })
            }
            R::WeakRetain => {
                self.weak_retain(arg(0)?)?;
                None
            }
            R::WeakRelease => {
                self.weak_release(arg(0)?)?;
                None
            }
            R::WeakPeek => {
                let b = arg(0)?;
                Some(if b == 0 || self.strong(b)? == 0 { 0 } else { b })
            }
            R::WeakLoad => {
                let b = arg(0)?;
                if b == 0 || self.strong(b)? == 0 {
                    Some(0)
                } else {
                    self.retain(b)?;
                    Some(b)
                }
            }
            R::IsA => {
                let (obj, target) = (arg(0)?, arg(1)?);
                let mut yes = 0;
                if obj != 0 {
                    let mut info = self.info(obj)?;
                    while info != 0 {
                        if info == target {
                            yes = 1;
                            break;
                        }
                        info = self.load(info + 32, MTy::Ptr)?;
                    }
                }
                Some(yes)
            }
            R::Rethrow => return Err(Raise::Failure(arg(0)?)),
            R::FailureText => {
                let (f, part, out) = (arg(0)?, arg(1)?, arg(2)?);
                let text = self.failure_text_all(f).map_err(Raise::Error)?;
                let start = 9usize;
                let end = start + self.load(f + 32, MTy::I64)? as usize;
                let bytes = if part == 0 { &text[start..end] } else { &text[(end + 1).min(text.len())..] };
                let bytes = bytes.strip_suffix(b"\n").unwrap_or(bytes).to_vec();
                self.new_str(out, &bytes)?;
                None
            }
            R::CloseFailed => {
                let f = arg(0)?;
                let body = self.body_of_failure(f)?;
                self.out.stderr.extend_from_slice(b"failure in close(), and the cleanup goes on: ");
                self.out.stderr.extend_from_slice(&body);
                self.release(f)?;
                None
            }
            R::Suppress => {
                let (first, second) = (arg(0)?, arg(1)?);
                let body = self.body_of_failure(second)?;
                if let Some(t) = self.failure_texts.get_mut(&first) {
                    t.extend_from_slice(b"suppressed: failure in close(): ");
                    t.extend_from_slice(&body);
                    let n = t.len() as u64;
                    self.store(first + 24, MTy::I64, n)?;
                }
                self.release(second)?;
                None
            }
            R::ArgCount => Some(self.args.len() as u64),
            R::ErrStart | R::ErrPass => {
                let site = arg(0)?;
                let f = &mut self.sched.fibers[self.sched.cur];
                if r == R::ErrStart {
                    f.err_sites.clear();
                    f.err_count = 0;
                }
                if f.err_sites.len() < ERR_SITES {
                    f.err_sites.push(site);
                }
                f.err_count += 1;
                None
            }
            R::ErrTrace => {
                let out = arg(0)?;
                let f = &self.sched.fibers[self.sched.cur];
                let (sites, count) = (f.err_sites.clone(), f.err_count);
                let mut shown = Vec::new();
                for site in sites {
                    let mut text = Vec::new();
                    let mut at = site;
                    loop {
                        let b = self.load(at, MTy::I8)? as u8;
                        if b == 0 {
                            break;
                        }
                        text.push(b);
                        at += 1;
                    }
                    let tab = text.iter().position(|&b| b == b'\t').unwrap_or(0);
                    let (name, place) = (text[..tab].to_vec(), text[(tab + 1).min(text.len())..].to_vec());
                    if !place.starts_with(b"<prelude>") {
                        shown.push((name, place));
                    }
                }
                let width = shown.iter().map(|(n, _)| n.len()).max().unwrap_or(0);
                let mut t = Vec::new();
                for (name, place) in &shown {
                    t.extend_from_slice(b"\n  at ");
                    t.extend_from_slice(name);
                    t.resize(t.len() + width + 2 - name.len(), b' ');
                    t.extend_from_slice(place);
                }
                if count > ERR_SITES {
                    t.extend_from_slice(format!("\n  ... {} more", count - ERR_SITES).as_bytes());
                }
                self.new_str(out, &t)?;
                None
            }
            R::ArgAt => {
                let (out, i) = (arg(0)?, arg(1)? as usize);
                let text = self.args.get(i).map(|s| s.as_bytes().to_vec()).unwrap_or_default();
                self.new_str(out, &text)?;
                None
            }
            R::Fs => {
                let (out, op) = (arg(0)?, arg(1)? as i64);
                // `LENT`, 8 among the flags: `b` names bytes of a list.
                let lent = (op / 1000) & 8 != 0;
                let op = if lent { op - 8000 } else { op };
                if (60..80).contains(&op) || (90..94).contains(&op) {
                    return unsupported("cryptography");
                }
                // `os.shutdownAsked` and `os.signals`: nothing asks an
                // interpreted program to end and no signal reaches it;
                // the interpreter itself ends when asked.
                if op == 54 {
                    let how = self.str_bytes(arg(2)?)?;
                    if how == b"wait" {
                        return unsupported("waiting to be asked to end (`os.awaitShutdown`)");
                    }
                    if how.starts_with(b"signal ") && how.split(|b| *b == b' ').count() > 2 {
                        return unsupported("waiting for a signal (`SignalEvents.next`)");
                    }
                    self.fs_status = 0;
                    self.new_str(arg(0)?, b"0")?;
                    return Ok(None);
                }
                if (40..1000).contains(&op) && op != 56 && op != RUNTIME_STATS && op != 83 {
                    return unsupported("sockets");
                }
                let a = String::from_utf8_lossy(&self.str_bytes(arg(2)?)?).into_owned();
                let mut b = self.str_bytes(arg(3)?)?;
                if lent {
                    let words: Vec<u64> =
                        String::from_utf8_lossy(&b).split(' ').map(|w| w.parse().unwrap_or(0)).collect();
                    let mut bytes = Vec::new();
                    if let [block, from, until] = words[..]
                        && block != 0
                    {
                        for at in from..until {
                            bytes.push(self.load(block + 32 + at, MTy::I8)? as u8);
                        }
                    }
                    b = bytes;
                }
                // Standard output and error, written without a line's end
                // (`term`), in order with `print`.
                let fd = a.split(' ').next().unwrap_or("");
                let std_stream = op == 13
                    && (fd == "1" || fd == "2")
                    && OPEN_FILES.with(|t| !t.borrow().0.contains_key(&(if fd == "1" { 1 } else { 2 })));
                // The standard input as a file (`fs.stdin()`): what has
                // arrived, up to the most asked for.
                if op % 1000 == 12 && fd == "0" {
                    let max = String::from_utf8_lossy(&b).trim().parse::<usize>().unwrap_or(0).min(16 << 20);
                    if self.stdin_at >= self.stdin.len() && self.stdin_process {
                        use std::io::Read;
                        let mut buf = vec![0; max.max(1)];
                        let n = std::io::stdin().lock().read(&mut buf).unwrap_or(0);
                        if n == 0 {
                            self.stdin_process = false;
                        }
                        self.stdin.extend_from_slice(&buf[..n]);
                    }
                    let rest = &self.stdin[self.stdin_at..];
                    let mut n = rest.len().min(max);
                    if (op / 1000) & 1 == 0 {
                        // Text is not cut inside a character.
                        while n < rest.len() && rest[n] & 0xC0 == 0x80 {
                            n += 1;
                        }
                    }
                    let got = rest[..n].to_vec();
                    self.stdin_at += n;
                    self.fs_status = 0;
                    self.new_str(arg(0)?, &got)?;
                    return Ok(None);
                }
                // A started program (`os.start`): while it has no answer
                // the other fibers run.
                if (34..=39).contains(&(op % 1000)) {
                    let begun = std::time::Instant::now();
                    let (mut attempt, mut ticket) = (0u32, 0usize);
                    let (status, text) = loop {
                        if let Some(answer) = child::op(op, &a, &b, attempt, &mut ticket, begun.elapsed()) {
                            break answer;
                        }
                        attempt += 1;
                        self.sleep(200_000)?;
                        // The interpreter's clock is not the machine's:
                        // the program gets real time to answer.
                        std::thread::sleep(std::time::Duration::from_micros(u64::from(attempt.min(20)) * 100));
                    };
                    self.fs_status = status;
                    self.new_str(out, &text)?;
                    return Ok(None);
                }
                let (status, text) = if std_stream {
                    if fd == "1" {
                        self.out.stdout.extend_from_slice(&b);
                    } else {
                        self.out.stderr.extend_from_slice(&b);
                    }
                    (0, Vec::new())
                } else if op == RUNTIME_STATS {
                    (0, self.runtime_stats().into_bytes())
                } else {
                    fs_op(op, &a, &b)
                };
                match op {
                    0 | 12 | 14 => self.counted.read += text.len() as u64,
                    1 | 2 | 13 | 15 if status == 0 => self.counted.written += b.len() as u64,
                    _ => {}
                }
                self.fs_status = status;
                self.new_str(out, &text)?;
                None
            }
            R::FsStatus => Some(self.fs_status as u64),
            R::ContextGet => {
                let c = self.sched.fibers[self.sched.cur].context;
                self.retain(c)?;
                Some(c)
            }
            R::ContextSwap => {
                let frame = arg(0)?;
                self.retain(frame)?;
                Some(std::mem::replace(&mut self.sched.fibers[self.sched.cur].context, frame))
            }
            R::FiberScopeGet => {
                let s = self.sched.fibers[self.sched.cur].scope;
                self.retain(s)?;
                Some(s)
            }
            R::FiberScopeSwap => {
                let s = arg(0)?;
                self.retain(s)?;
                Some(std::mem::replace(&mut self.sched.fibers[self.sched.cur].scope, s))
            }
            // The interpreter runs its fibers on one thread.
            R::HandOver => None,
            R::SetExitStatus => {
                self.exit_status = arg(0)? as i64;
                None
            }
            R::ReadLine => {
                let out = arg(0)?;
                if self.stdin_process && !self.stdin[self.stdin_at..].contains(&b'\n') {
                    use std::io::BufRead;
                    let mut line = Vec::new();
                    let n = std::io::stdin().lock().read_until(b'\n', &mut line).unwrap_or(0);
                    if n == 0 {
                        self.stdin_process = false;
                    }
                    self.stdin.extend_from_slice(&line);
                }
                if self.stdin_at >= self.stdin.len() {
                    return Ok(Some(0));
                }
                let rest = &self.stdin[self.stdin_at..];
                let end = rest.iter().position(|&b| b == b'\n');
                let mut line = &rest[..end.unwrap_or(rest.len())];
                self.stdin_at += end.map_or(rest.len(), |e| e + 1);
                if let Some(l) = line.strip_suffix(b"\r") {
                    line = l;
                }
                let text = String::from_utf8_lossy(line).into_owned().into_bytes();
                self.new_str(out, &text)?;
                Some(1)
            }
            R::Poll => {
                self.poll()?;
                None
            }
            // The interpreter always has its collector.
            R::UseCycles => None,
            // The interpreter frees everything, at the end of `main` too.
            // Any code may run where an object to close is made.
            R::EffectNew => {
                if self.cycles.waiting {
                    self.collect(true)?;
                }
                None
            }
            R::MainEnd => None,
            // One thread runs the program, so the words are plain memory.
            // Fibers interleave at polls, inside an operation too, so a
            // retired word waits until no operation is under way.
            R::AtomicLoad => Some(self.load(arg(0)? + 32 + arg(1)? * 8, MTy::I64)?),
            R::AtomicStore => {
                self.store(arg(0)? + 32 + arg(1)? * 8, MTy::I64, arg(2)?)?;
                None
            }
            R::AtomicSwap | R::AtomicAdd | R::AtomicCas => {
                let at = arg(0)? + 32 + arg(1)? * 8;
                let old = self.load(at, MTy::I64)?;
                let new = match r {
                    R::AtomicSwap => Some(arg(2)?),
                    R::AtomicAdd => Some(old.wrapping_add(arg(2)?)),
                    _ if old == arg(2)? => Some(arg(3)?),
                    _ => None,
                };
                if let Some(v) = new {
                    self.store(at, MTy::I64, v)?;
                }
                Some(old)
            }
            R::WordOf | R::WordRef => {
                self.retain(arg(0)?)?;
                Some(arg(0)?)
            }
            // A negative word: an `Atomic`'s object another fiber's change
            // kept from being published.
            R::WordRelease => {
                self.counted.atomic_retries += u64::from((arg(0)? as i64) < 0);
                self.release((arg(0)? as i64).unsigned_abs())?;
                None
            }
            R::WordRetire => {
                let w = (arg(0)? as i64).unsigned_abs();
                let f = &mut self.sched.fibers[self.sched.cur];
                if f.locks > 0 {
                    f.later.push(w);
                } else {
                    self.retired.push(w);
                    self.flush_retired()?;
                }
                None
            }
            R::EpochEnter => {
                self.epoch_depth += 1;
                None
            }
            R::EpochLeave => {
                self.epoch_depth -= 1;
                self.flush_retired()?;
                None
            }
            R::Stripe => Some(0),
            R::FiberStart => Some(self.fiber_start(arg(0)?, arg(1)?, arg(2)? != 0)?),
            R::FiberWait => {
                self.fiber_wait(arg(0)?, true)?;
                None
            }
            R::FiberJoin => {
                self.fiber_join(arg(0)?)?;
                None
            }
            R::Sleep => {
                self.sleep(arg(0)? as i64)?;
                None
            }
            R::MonitorEnter | R::ShortEnter => {
                self.monitor_enter(arg(0)?)?;
                None
            }
            R::MonitorExit | R::ShortExit => {
                self.monitor_exit(arg(0)?)?;
                None
            }
            R::MonitorWait | R::MonitorRewait => {
                self.monitor_wait(arg(0)?, matches!(r, R::MonitorRewait))?;
                None
            }
            R::MonitorEnterPair => {
                let (a, b) = (arg(0)?, arg(1)?);
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                self.monitor_enter(lo)?;
                if hi != lo {
                    self.monitor_enter(hi)?;
                }
                None
            }
            R::MonitorEnterOrder => {
                self.monitor_enter(arg(0)?)?;
                self.monitor_enter(arg(1)?)?;
                None
            }
            R::MonitorExitPair => {
                let (a, b) = (arg(0)?, arg(1)?);
                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                if hi != lo {
                    self.monitor_exit(hi)?;
                }
                self.monitor_exit(lo)?;
                None
            }
            R::CheckCancelled => {
                self.check_cancelled()?;
                None
            }
            R::TaskWait => {
                let task = arg(0)?;
                // Only the last holder of a task waits for it.
                if task == 0 || self.load(task, MTy::I64)? & 0xFFFF_FFFF > 1 {
                    self.task_end_wait(0)?;
                } else {
                    let fiber = self.load(task + arg(1)?, MTy::I64)?;
                    self.task_end_wait(fiber)?;
                }
                None
            }
            R::TaskFailed => {
                self.task_failed(arg(0)?)?;
                None
            }
            R::CatchEnter => Some(self.catch_enter()),
            R::TasksFailing => Some(self.tasks_failing(arg(0)? != 0).into()),
            R::Shield => {
                self.shield(arg(0)? as i64 > 0)?;
                None
            }
            R::CatchLeave => {
                self.catch_leave(arg(0)?)?;
                None
            }
            R::TaskCancel => {
                self.task_cancel(arg(0)?, arg(1)?)?;
                None
            }
            R::TimeoutArm => Some(self.timeout_arm(arg(0)? as i64)),
            R::TimeoutDisarm => {
                self.timeout_disarm(arg(0)?);
                None
            }
            R::TimeoutFire => {
                self.timeout_fire(arg(0)?);
                None
            }
            R::IsTimeout => Some(u64::from(self.load(arg(0)? + 40, MTy::I64)? == arg(1)?)),
            R::Now => Some(self.now()),
            // Already on virtual time: a simulation only takes its own
            // schedule.
            R::SimEnter => {
                self.sched.sim_enter(arg(0)?, arg(1)? != 0);
                Some(1)
            }
            R::ClockGroup => {
                if arg(0)? >= 2 {
                    self.clock_settle()?;
                }
                Some(0)
            }
            R::SimLeave => {
                self.sched.sim_leave();
                None
            }
            // Virtual time, as the processor time of the whole run.
            R::CpuNow => Some(self.now()),
            // The reference interpreter runs on virtual time: the wall
            // clock starts at 2026-01-01T00:00:00Z and follows it.
            R::WallNow => Some(self.now().saturating_add(WALL_START)),
            R::TaskFailure => {
                let slot = arg(0)?;
                let word = self.load(slot, MTy::I64)?;
                let f = word & !1;
                if f != 0 {
                    self.store(slot, MTy::I64, word | 1)?;
                    self.retain(f)?;
                }
                Some(self.seen_by_owner(f)?)
            }
            R::TaskDropFailure => {
                let slot = arg(0)?;
                let word = self.load(slot, MTy::I64)?;
                let f = word & !1;
                if f != 0 {
                    let cancelled = self.load(f + 40, MTy::I64)? != 0 || self.owned_failures.contains(&f);
                    if word & 1 == 0 && !cancelled {
                        let text = self.failure_text_all(f).map_err(Raise::Error)?;
                        self.out.stderr.extend_from_slice(&text);
                        return Err(Raise::Exit(FAILURE_STATUS));
                    }
                    self.release(f)?;
                }
                None
            }
            R::OnceBegin => Some(u64::from(self.once_begin(arg(0)?, arg(1)?)?)),
            R::OnceDone => {
                let (cell, v) = (arg(0)?, arg(1)?);
                self.store(cell, MTy::I64, 2)?;
                self.store(cell + 8, MTy::Ptr, v)?;
                self.once_finish(cell)?;
                None
            }
            R::OnceFail => {
                let (cell, v) = (arg(0)?, arg(1)?);
                self.store(cell, MTy::I64, 3)?;
                self.store(cell + 8, MTy::Ptr, v)?;
                self.once_finish(cell)?;
                None
            }
            R::OnceFailed => Some(u64::from(self.load(arg(0)?, MTy::I64)? == 3)),
            R::OnceFailure => {
                let f = self.load(arg(0)? + 8, MTy::Ptr)?;
                self.retain(f)?;
                Some(f)
            }
            R::OnceValue => Some(self.load(arg(0)? + 8, MTy::Ptr)?),
            other => return unsupported(format!("the runtime function `{}`", other.symbol())),
        })
    }

    fn fmt(&mut self, out: u64, text: String) -> Result<Option<u64>, Raise> {
        self.new_str(out, text.as_bytes())?;
        Ok(None)
    }

    /// A number's text in `room`, 40 bytes of the caller's: an immortal
    /// header, then the digits (`dovy_rt_fmt_i64_in`).
    fn fmt_in(&mut self, out: u64, text: String, room: u64) -> Result<Option<u64>, Raise> {
        let bytes = text.as_bytes();
        debug_assert!(bytes.len() <= 24, "a number's text fits its room");
        self.store(room, MTy::I64, IMMORTAL)?;
        self.store(room + 8, MTy::Ptr, 0)?;
        self.bytes_mut(room + 16, bytes.len())?.copy_from_slice(bytes);
        self.store(out, MTy::Ptr, room + 16)?;
        self.store(out + 8, MTy::I64, bytes.len() as u64)?;
        Ok(None)
    }

    fn list_reserve(&mut self, slot: u64, size: u64, extra: u64, retain: u64, info: u64) -> Result<(), Raise> {
        const HEAD: u64 = 32;
        let atomic = if size >> 63 != 0 { ATOMIC } else { 0 };
        let size = size & (u64::MAX >> 1);
        let old = self.load(slot, MTy::Ptr)?;
        if old == 0 {
            if extra > 0 {
                let new = self.new_list(size, extra.max(4), info, atomic)?;
                self.store(slot, MTy::Ptr, new)?;
            }
            return Ok(());
        }
        let len = self.load(old + 16, MTy::I64)?;
        let cap = self.load(old + 24, MTy::I64)?;
        let need = len + extra;
        let unique = self.count(old)? & (STRONG | WEAK | IMMORTAL | BUFFERED) == 1;
        if unique && need <= cap {
            return Ok(());
        }
        let cap = if need > cap { need.max(cap + cap / 2).max(4) } else { cap };
        if unique {
            // A reallocation: a new block, the old one gone.
            let new = self.block((HEAD + cap * size) as usize, Kind::Heap);
            let keep = ((HEAD + len * size) as usize).min(self.block_len(old));
            self.copy(new, old, keep)?;
            self.store(new + 24, MTy::I64, cap)?;
            self.free(old)?;
            self.store(slot, MTy::Ptr, new)?;
            return Ok(());
        }
        let old_info = self.info(old)?;
        let new = self.new_list(size, cap, if old_info == 0 { info } else { old_info }, atomic)?;
        self.copy(new + HEAD, old + HEAD, (len * size) as usize)?;
        self.store(new + 16, MTy::I64, len)?;
        if retain != 0 {
            self.call_addr_c(retain, &[new])?;
        }
        self.release(old)?;
        self.store(slot, MTy::Ptr, new)?;
        Ok(())
    }

    fn block_len(&self, a: u64) -> usize {
        self.blocks.get((a >> 32) as usize).and_then(|b| b.as_ref()).map_or(0, |b| b.bytes.len())
    }

    fn new_list(&mut self, size: u64, cap: u64, info: u64, atomic: u64) -> Result<u64, Raise> {
        let b = self.block((32 + cap * size) as usize, Kind::Heap);
        self.store(b, MTy::I64, 1 | atomic)?;
        self.store(b + 8, MTy::Ptr, info)?;
        self.store(b + 16, MTy::I64, 0)?;
        self.store(b + 24, MTy::I64, cap)?;
        Ok(b)
    }

    /// Give up the values of the `lazy let`s, as the runtime does at the
    /// end.
    fn release_onces(&mut self) -> Result<bool, Raise> {
        // Most recent first, and again for what a release computed afresh.
        let mut any = false;
        while self.release_once(false)? {
            any = true;
        }
        Ok(any)
    }

    /// The next cell to release: the most recent, but while tasks still run
    /// those that may hold tasks go first, and each cell once before those
    /// computed meanwhile. As the runtime's `next_once`.
    fn next_once(&mut self) -> Option<u64> {
        let shared = self.sched.tasks_live();
        let tasks = &self.once_tasks;
        let holding = |cells: &[u64]| cells.iter().rposition(|c| tasks.contains(c));
        let more = self.once_pass.is_empty() || self.once_joins < ROOT_SCOPES && holding(&self.onces).is_some();
        if !shared || holding(&self.once_pass).is_none() && more {
            self.once_joins += u32::from(shared && !self.once_pass.is_empty());
            self.once_pass.append(&mut self.onces);
        }
        let first = holding(&self.once_pass).filter(|_| shared);
        match first {
            Some(at) => Some(self.once_pass.remove(at)),
            None => self.once_pass.pop(),
        }
    }

    /// Give up the root scope, whose tasks read the other `lazy let`s, or
    /// else, unless it is asked for alone, the most recent value; whether
    /// there was one.
    fn release_once(&mut self, root_alone: bool) -> Result<bool, Raise> {
        let next = match self.onces.iter().position(|c| Some(*c) == self.root_scope) {
            Some(at) => {
                self.root_ends += 1;
                if self.root_ends > ROOT_SCOPES {
                    self.out.stderr.extend_from_slice(b"failure: the root scope does not end: a task that is cancelled starts another one each time\n");
                    return Err(Raise::Exit(FAILURE_STATUS));
                }
                Some(self.onces.remove(at))
            }
            None if root_alone => None,
            None => {
                self.root_ends = 0;
                self.next_once()
            }
        };
        let Some(cell) = next else { return Ok(false) };
        let state = self.load(cell, MTy::I64)?;
        if state >= 2 {
            let v = self.load(cell + 8, MTy::Ptr)?;
            self.store(cell, MTy::I64, 0)?;
            self.release(v)?;
        }
        Ok(true)
    }
}

/// How many root scopes the end of the program closes in a row: more are
/// tasks that never stop starting others.
const ROOT_SCOPES: u32 = 100;

fn err(r: Raise) -> Error {
    match r {
        Raise::Error(e) => e,
        Raise::Failure(_) | Raise::Exit(_) | Raise::Stop => Error::Fault("a failure while setting up memory".into()),
    }
}

fn func_addr(f: FuncId) -> u64 {
    addr(FUNC_BLOCKS + u64::from(f.0), 0)
}

fn size_of(ty: MTy) -> usize {
    match ty {
        MTy::I8 => 1,
        MTy::I16 => 2,
        MTy::I32 | MTy::F32 => 4,
        MTy::I64 | MTy::F64 | MTy::Ptr => 8,
        MTy::Agg(_) => 8,
        MTy::Vec(..) => unreachable!("vectors are written out lane by lane"),
    }
}

/// The hash keys, as the runtime makes them (chapter 28.3): from
/// `DOVY_HASH_SEED` when it is set, so that a run matches a compiled one
/// with the same seed, and random otherwise.
fn hash_keys() -> [u64; 4] {
    static KEYS: std::sync::OnceLock<[u64; 4]> = std::sync::OnceLock::new();
    *KEYS.get_or_init(|| {
        let fixed = std::env::var("DOVY_HASH_SEED").ok().and_then(|v| v.trim().parse::<u64>().ok());
        let mut state = fixed.unwrap_or_else(|| {
            use std::hash::{BuildHasher, Hasher};
            std::collections::hash_map::RandomState::new().build_hasher().finish()
        });
        let mut keys = [0u64; 4];
        for k in &mut keys {
            state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            *k = (z ^ (z >> 31)) | 1;
        }
        keys
    })
}

fn fold_mul(a: u64, b: u64) -> u64 {
    let p = u128::from(a) * u128::from(b);
    (p as u64) ^ ((p >> 64) as u64)
}

/// The runtime's `hash_bytes`: `k[0]` is the seed and the others secrets.
fn hash_bytes(p: &[u8], k: [u64; 4]) -> u64 {
    const M5: u64 = 0x1d8e_4e27_c47d_124f;
    let r8 = |i: usize| u64::from_le_bytes(p[i..i + 8].try_into().unwrap());
    let r4 = |i: usize| u64::from(u32::from_le_bytes(p[i..i + 4].try_into().unwrap()));
    let n = p.len();
    let mut seed = k[0];
    let (a, b) = match n {
        0 => return fold_mul(seed ^ k[1], M5),
        1..=3 => (u64::from(p[0]) | u64::from(p[n >> 1]) << 8 | u64::from(p[n - 1]) << 16, 0),
        4..=8 => {
            if n == 8 {
                (r8(0), r8(0))
            } else {
                (r4(0), r4(n - 4))
            }
        }
        9..=16 => (r8(0), r8(n - 8)),
        _ => {
            let mut i = 0;
            let mut left = n;
            if left > 48 {
                let (mut s1, mut s2) = (seed, seed);
                while left > 48 {
                    seed = fold_mul(r8(i) ^ k[1], r8(i + 8) ^ seed);
                    s1 = fold_mul(r8(i + 16) ^ k[2], r8(i + 24) ^ s1);
                    s2 = fold_mul(r8(i + 32) ^ k[3], r8(i + 40) ^ s2);
                    i += 48;
                    left -= 48;
                }
                seed ^= s1 ^ s2;
            }
            while left > 16 {
                seed = fold_mul(r8(i) ^ k[1], r8(i + 8) ^ seed);
                i += 16;
                left -= 16;
            }
            (r8(i + left - 16), r8(i + left - 8))
        }
    };
    fold_mul(M5 ^ n as u64, fold_mul(a ^ k[1], b ^ seed))
}

fn hash_mix(h: u64, x: u64) -> u64 {
    fold_mul(h ^ x, 0x9E37_79B9_7F4A_7C15)
}

fn trap_message(kind: TrapKind) -> &'static [u8] {
    match kind {
        TrapKind::Overflow => b"integer overflow",
        TrapKind::DivideByZero => b"division by zero",
        TrapKind::ShiftOutOfRange => b"shift amount out of range",
        TrapKind::LossyConversion => {
            b"the number does not fit in the type it is converted to: it is outside its range or has a fraction"
        }
        TrapKind::NegativeExponent => b"negative exponent in an integer power",
        TrapKind::Requirement => b"requirement failed",
        TrapKind::Assertion => b"assertion failed",
        TrapKind::IndexOutOfRange => b"index out of range",
    }
}

fn bits_of(n: Num) -> u8 {
    match n {
        Num::Half { .. } => 16,
        Num::Int { bits, .. } | Num::Float { bits } => bits,
    }
}

/// The low `bits` of `v`, sign-extended.
fn sext(v: u64, bits: u8) -> i64 {
    if bits >= 64 { v as i64 } else { ((v << (64 - bits)) as i64) >> (64 - bits) }
}

fn trunc(v: u64, bits: u8) -> u64 {
    if bits >= 64 { v } else { v & ((1u64 << bits) - 1) }
}

fn int_min(bits: u8) -> i64 {
    if bits >= 64 { i64::MIN } else { -(1i64 << (bits - 1)) }
}

fn int_range(bits: u8, signed: bool) -> (i128, i128) {
    if signed { (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1) } else { (0, (1i128 << bits) - 1) }
}

/// An arithmetic operation, or the check it fails.
fn binary(op: BinOp, num: Num, a: u64, b: u64) -> Result<u64, TrapKind> {
    match num {
        Num::Half { .. } => unreachable!("halves are written out in lowering"),
        Num::Float { bits: 32 } => {
            let (x, y) = (f32::from_bits(a as u32), f32::from_bits(b as u32));
            Ok(match op {
                BinOp::Add => u64::from((x + y).to_bits()),
                BinOp::Sub => u64::from((x - y).to_bits()),
                BinOp::Mul => u64::from((x * y).to_bits()),
                BinOp::Div => u64::from((x / y).to_bits()),
                BinOp::Eq => u64::from(x == y),
                BinOp::Ne => u64::from(x != y),
                BinOp::Lt => u64::from(x < y),
                BinOp::Le => u64::from(x <= y),
                BinOp::Gt => u64::from(x > y),
                BinOp::Ge => u64::from(x >= y),
                _ => 0,
            })
        }
        Num::Float { .. } => {
            let (x, y) = (f64::from_bits(a), f64::from_bits(b));
            Ok(match op {
                BinOp::Add => (x + y).to_bits(),
                BinOp::Sub => (x - y).to_bits(),
                BinOp::Mul => (x * y).to_bits(),
                BinOp::Div => (x / y).to_bits(),
                BinOp::Eq => u64::from(x == y),
                BinOp::Ne => u64::from(x != y),
                BinOp::Lt => u64::from(x < y),
                BinOp::Le => u64::from(x <= y),
                BinOp::Gt => u64::from(x > y),
                BinOp::Ge => u64::from(x >= y),
                _ => 0,
            })
        }
        Num::Int { bits, signed } => {
            let (x, y) = if signed {
                (sext(a, bits) as i128, sext(b, bits) as i128)
            } else {
                (trunc(a, bits) as i128, trunc(b, bits) as i128)
            };
            let (lo, hi) = int_range(bits, signed);
            let fits = |v: i128| if v < lo || v > hi { Err(TrapKind::Overflow) } else { Ok(trunc(v as u64, bits)) };
            match op {
                BinOp::Add => fits(x + y),
                BinOp::Sub => fits(x - y),
                BinOp::Mul => fits(x * y),
                BinOp::Div | BinOp::Rem => {
                    if y == 0 {
                        return Err(TrapKind::DivideByZero);
                    }
                    if op == BinOp::Div {
                        fits(if signed { x / y } else { (x as u128 / y as u128) as i128 })
                    } else if signed && y == -1 {
                        Ok(0)
                    } else {
                        Ok(trunc((x % y) as u64, bits))
                    }
                }
                BinOp::Shl | BinOp::Shr => {
                    let amount = trunc(b, bits);
                    if amount >= u64::from(bits) {
                        return Err(TrapKind::ShiftOutOfRange);
                    }
                    Ok(match (op, signed) {
                        (BinOp::Shl, _) => trunc(a << amount, bits),
                        (_, true) => trunc((sext(a, bits) >> amount) as u64, bits),
                        (_, false) => trunc(a, bits) >> amount,
                    })
                }
                BinOp::And => Ok(trunc(a & b, bits)),
                BinOp::Or => Ok(trunc(a | b, bits)),
                BinOp::Xor => Ok(trunc(a ^ b, bits)),
                BinOp::AddWrap => Ok(trunc(a.wrapping_add(b), bits)),
                BinOp::SubWrap => Ok(trunc(a.wrapping_sub(b), bits)),
                BinOp::MulWrap => Ok(trunc(a.wrapping_mul(b), bits)),
                BinOp::Eq => Ok(u64::from(x == y)),
                BinOp::Ne => Ok(u64::from(x != y)),
                BinOp::Lt => Ok(u64::from(x < y)),
                BinOp::Le => Ok(u64::from(x <= y)),
                BinOp::Gt => Ok(u64::from(x > y)),
                BinOp::Ge => Ok(u64::from(x >= y)),
            }
        }
    }
}

/// A numeric conversion, or `None` when it fails.
fn cast(from: Num, to: Num, v: u64) -> Option<u64> {
    match (from, to) {
        (Num::Half { .. }, _) | (_, Num::Half { .. }) => unreachable!("halves are written out in lowering"),
        (Num::Int { bits: fb, signed: fs }, Num::Int { bits: tb, signed: ts }) => {
            let x = if fs { sext(v, fb) as i128 } else { trunc(v, fb) as i128 };
            let (lo, hi) = int_range(tb, ts);
            (lo..=hi).contains(&x).then(|| trunc(x as u64, tb))
        }
        (Num::Int { bits, signed }, Num::Float { bits: tb }) => {
            let x = if signed { sext(v, bits) as f64 } else { trunc(v, bits) as f64 };
            // `u64` and `i64` convert to `f32` directly, not through `f64`.
            Some(if tb == 32 {
                let f = if signed { sext(v, bits) as f32 } else { trunc(v, bits) as f32 };
                u64::from(f.to_bits())
            } else {
                x.to_bits()
            })
        }
        (Num::Float { bits: fb }, Num::Int { bits, signed }) => {
            let x = if fb == 32 { f64::from(f32::from_bits(v as u32)) } else { f64::from_bits(v) };
            if x.is_nan() || x.trunc() != x {
                return None;
            }
            let (lo, hi) = if signed {
                (-(2f64.powi(bits as i32 - 1)), 2f64.powi(bits as i32 - 1))
            } else {
                (0.0, 2f64.powi(bits as i32))
            };
            if x < lo || x >= hi {
                return None;
            }
            Some(if signed { trunc(x as i64 as u64, bits) } else { trunc(x as u64, bits) })
        }
        (Num::Float { bits: 32 }, Num::Float { .. }) => Some(f64::from(f32::from_bits(v as u32)).to_bits()),
        (Num::Float { .. }, Num::Float { .. }) => {
            let x = f64::from_bits(v);
            let r = x as f32;
            if r.is_infinite() && x.is_finite() {
                return None;
            }
            Some(u64::from(r.to_bits()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_checks_as_compiled_code_does() {
        let i8s = Num::Int { bits: 8, signed: true };
        assert_eq!(binary(BinOp::Add, i8s, 127, 1), Err(TrapKind::Overflow));
        assert_eq!(binary(BinOp::Add, i8s, 0xFF, 1), Ok(0));
        assert_eq!(binary(BinOp::Div, i8s, 0x80, 0xFF), Err(TrapKind::Overflow));
        assert_eq!(binary(BinOp::Rem, i8s, 0x80, 0xFF), Ok(0));
        assert_eq!(binary(BinOp::Shl, i8s, 1, 8), Err(TrapKind::ShiftOutOfRange));
        let u64s = Num::Int { bits: 64, signed: false };
        assert_eq!(binary(BinOp::Sub, u64s, 0, 1), Err(TrapKind::Overflow));
        assert_eq!(binary(BinOp::Lt, Num::Int { bits: 64, signed: true }, (-1i64) as u64, 0), Ok(1));
        assert_eq!(cast(Num::Int { bits: 64, signed: true }, Num::Int { bits: 8, signed: false }, 256), None);
        assert_eq!(cast(Num::Float { bits: 64 }, Num::Int { bits: 64, signed: true }, 2.5f64.to_bits()), None);
        assert_eq!(
            cast(Num::Float { bits: 64 }, Num::Int { bits: 64, signed: true }, (-3.0f64).to_bits()),
            Some((-3i64) as u64)
        );
    }
}

/// Remove a file. On Windows, with POSIX semantics as the runtime does:
/// the name goes at once, even while the file is open, so that its
/// directory can be removed next.
fn remove_file(path: &str) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetFileInformationByHandle(file: *mut std::ffi::c_void, class: u32, info: *const u32, size: u32) -> i32;
        }
        const DELETE: u32 = 0x0001_0000;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        // FileDispositionInfoEx: delete, with POSIX semantics, ignoring the
        // read-only attribute.
        const DISPOSITION_EX: u32 = 21;
        let flags: u32 = 1 | 2 | 0x10;
        // A link to a directory is removed as a link, as the runtime does.
        if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
            && let Ok(f) = std::fs::OpenOptions::new()
                .access_mode(DELETE)
                .share_mode(7)
                .custom_flags(OPEN_REPARSE_POINT)
                .open(path)
            // SAFETY: the handle is open; the information is one 32-bit word.
            && unsafe { SetFileInformationByHandle(f.as_raw_handle(), DISPOSITION_EX, &flags, 4) } != 0
        {
            return Ok(());
        }
        // A link to a directory is a directory entry to Windows:
        // `RemoveDirectoryW` removes the link, never what it leads to.
        use std::os::windows::fs::MetadataExt;
        const ATTRIBUTE_DIRECTORY: u32 = 0x10;
        if std::fs::symlink_metadata(path)
            .is_ok_and(|m| m.file_type().is_symlink() && m.file_attributes() & ATTRIBUTE_DIRECTORY != 0)
        {
            return std::fs::remove_dir(path);
        }
    }
    std::fs::remove_file(path)
}

/// A file operation of the `fs` package, as the runtime's `dovy_rt_fs`
/// does it: its status (`kind * 10000 + errno`) and its text result.
/// `runtime.stats()`, among the operations of `RuntimeFn::Fs`.
/// The wall clock when an interpreted program starts, the same each run.
const WALL_START: u64 = 1_767_225_600_000_000_000;
const RUNTIME_STATS: i64 = 80;

fn fs_op(op: i64, a: &str, b: &[u8]) -> (i64, Vec<u8>) {
    use std::io::{ErrorKind as K, Write};
    // Flags added to an operation, in thousands: 1 reads bytes, not text;
    // 2 is direct I/O, which the interpreter does through the page cache.
    let (op, binary) = (op % 1000, (op / 1000) & 1 != 0);
    let fail = |e: std::io::Error| {
        let kind = match e.kind() {
            K::NotFound => 1,
            K::PermissionDenied => 2,
            K::AlreadyExists => 3,
            K::NotADirectory => 4,
            K::IsADirectory => 5,
            K::DirectoryNotEmpty => 6,
            _ => 9,
        };
        (kind * 10000 + i64::from(e.raw_os_error().unwrap_or(0)), Vec::new())
    };
    let b_text = || String::from_utf8_lossy(b).into_owned();
    let done = |r: std::io::Result<()>| r.map_or_else(fail, |()| (0, Vec::new()));
    match op {
        0 => match std::fs::read(a) {
            Ok(t) if binary || std::str::from_utf8(&t).is_ok() => (0, t),
            Ok(_) => (7 * 10000, Vec::new()),
            // Windows refuses to open a directory (access denied).
            Err(_) if std::path::Path::new(a).is_dir() => (5 * 10000, Vec::new()),
            Err(e) => fail(e),
        },
        1 => done(std::fs::write(a, b)),
        2 => done(std::fs::OpenOptions::new().append(true).create(true).open(a).and_then(|mut f| f.write_all(b))),
        3 => done(std::fs::metadata(a).map(|_| ())),
        4 => done(remove_file(a)),
        5 if b == b"p" => {
            if let Some(parent) = std::path::Path::new(a).parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            done(std::fs::create_dir(a))
        }
        5 => done(std::fs::create_dir(a)),
        6 => match std::fs::read_dir(a) {
            Ok(entries) => {
                let mut out = Vec::new();
                for e in entries.flatten() {
                    out.extend_from_slice(e.file_name().to_string_lossy().as_bytes());
                    out.push(0);
                }
                (0, out)
            }
            Err(e) => fail(e),
        },
        7 => done(std::fs::rename(a, b_text())),
        8 => match std::fs::metadata(a) {
            Ok(m) if m.is_dir() => (0, b"d".to_vec()),
            Ok(m) => (0, format!("f{}", m.len()).into_bytes()),
            Err(e) => fail(e),
        },
        9 => done(std::fs::remove_dir(a)),
        // `memory.stats()`: the interpreter has no pool of its own.
        24 => (0, b"chunk 0".to_vec()),
        // `fs.walk`'s kind, device, inode and size.
        23 => {
            let m = if b == b"l" { std::fs::symlink_metadata(a) } else { std::fs::metadata(a) };
            match m {
                Ok(m) => {
                    let t = m.file_type();
                    let kind = if t.is_symlink() {
                        "l"
                    } else if t.is_dir() {
                        "d"
                    } else if t.is_file() {
                        "f"
                    } else {
                        "o"
                    };
                    #[cfg(unix)]
                    let (dev, ino) = {
                        use std::os::unix::fs::MetadataExt;
                        (m.dev(), m.ino())
                    };
                    // Elsewhere what the path leads to, by its final path,
                    // stands for the device and inode.
                    #[cfg(not(unix))]
                    let (dev, ino) = {
                        use std::hash::{Hash, Hasher};
                        let mut h = std::collections::hash_map::DefaultHasher::new();
                        std::fs::canonicalize(a).unwrap_or_else(|_| a.into()).hash(&mut h);
                        (0u64, h.finish())
                    };
                    #[cfg(unix)]
                    let bits = {
                        use std::os::unix::fs::PermissionsExt;
                        m.permissions().mode() & 0o7777
                    };
                    #[cfg(not(unix))]
                    let bits = match (m.is_dir(), m.permissions().readonly()) {
                        (true, false) => 0o777,
                        (true, true) => 0o555,
                        (false, false) => 0o666,
                        (false, true) => 0o444,
                    };
                    // The last change, in nanoseconds since 1970.
                    let modified = m
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_nanos().min(i64::MAX as u128) as i64);
                    (0, format!("{kind} {dev} {ino} {} {modified} {bits}", m.len()).into_bytes())
                }
                Err(e) => fail(e),
            }
        }
        10 => {
            let mut o = std::fs::OpenOptions::new();
            match b.first() {
                Some(b'r') => o.read(true),
                Some(b'w') => o.write(true).create(true).truncate(true),
                Some(b'a') => o.append(true).create(true),
                Some(b'x') => o.write(true).create_new(true),
                _ => o.read(true).write(true).create(true),
            };
            match o.open(a) {
                Ok(f) => {
                    let id = OPEN_FILES.with(|t| {
                        let mut t = t.borrow_mut();
                        t.1 += 1;
                        let id = t.1;
                        t.0.insert(id, f);
                        id
                    });
                    (0, id.to_string().into_bytes())
                }
                Err(e) => fail(e),
            }
        }
        // Windows has no directory to sync: its metadata is written
        // through (as in the runtime, which checks the directory is there).
        18 if cfg!(windows) => done(std::fs::metadata(a).map(|_| ())),
        18 => done(std::fs::File::open(a).and_then(|f| f.sync_all())),
        11..=19 | 22 | 55 => {
            use std::io::{Read, Seek, SeekFrom};
            let mut nums = a.split(' ').map(|n| n.parse::<i64>().unwrap_or(-1));
            let (fd, x) = (nums.next().unwrap_or(-1), nums.next().unwrap_or(-1));
            let b_nums: Vec<i64> = b_text().split(' ').map(|n| n.parse().unwrap_or(-1)).collect();
            OPEN_FILES.with(|t| {
                let mut t = t.borrow_mut();
                if op == 11 {
                    return if t.0.remove(&fd).is_some() { (0, Vec::new()) } else { (9 * 10000 + 9, Vec::new()) };
                }
                let Some(f) = t.0.get_mut(&fd) else {
                    return (9 * 10000 + 9, Vec::new());
                };
                // The advisory lock (`File.tryLock`, `File.unlock`), which
                // never waits: "1", or "0" when another open file holds it.
                if op == 55 {
                    use std::fs::TryLockError;
                    // A lock held the other way is given up first, on
                    // every system.
                    if matches!(b.first(), Some(b'x' | b's')) && cfg!(windows) {
                        let _ = f.unlock();
                    }
                    let got = match b.first() {
                        Some(b'x') => f.try_lock(),
                        Some(b's') => f.try_lock_shared(),
                        _ => f.unlock().map_err(TryLockError::Error),
                    };
                    return match got {
                        Ok(()) => (0, b"1".to_vec()),
                        Err(TryLockError::WouldBlock) => (0, b"0".to_vec()),
                        Err(TryLockError::Error(e)) => fail(e),
                    };
                }
                // A read that would end inside a UTF-8 sequence completes it.
                let read_more = |f: &mut std::fs::File, mut buf: Vec<u8>| -> std::io::Result<Vec<u8>> {
                    if binary {
                        return Ok(buf);
                    }
                    // At most the three bytes that end a character.
                    let most = buf.len() + 3;
                    loop {
                        let mut more = 0;
                        for k in 1..=buf.len().min(3) {
                            let c = buf[buf.len() - k];
                            if c & 0xC0 == 0x80 {
                                continue;
                            }
                            let w = if c >= 0xF0 {
                                4
                            } else if c >= 0xE0 {
                                3
                            } else if c >= 0xC0 {
                                2
                            } else {
                                1
                            };
                            more = w - k.min(w);
                            break;
                        }
                        more = more.min(most - buf.len());
                        if more == 0 {
                            return Ok(buf);
                        }
                        let mut extra = vec![0; more];
                        let n = f.read(&mut extra)?;
                        if n == 0 {
                            return Ok(buf);
                        }
                        buf.extend_from_slice(&extra[..n]);
                    }
                };
                let r: std::io::Result<Vec<u8>> = match op {
                    12 => {
                        let mut buf = vec![0; b_nums[0].clamp(0, 16 << 20) as usize];
                        f.read(&mut buf).and_then(|n| {
                            buf.truncate(n);
                            if n == 0 { Ok(buf) } else { read_more(f, buf) }
                        })
                    }
                    13 => f.write_all(b).map(|()| Vec::new()),
                    14 => {
                        let (off, count) = (b_nums[0], b_nums.get(1).copied().unwrap_or(0));
                        let here = f.stream_position();
                        let mut buf = vec![0; count.clamp(0, 16 << 20) as usize];
                        let r = f.seek(SeekFrom::Start(off as u64)).and_then(|_| {
                            let mut got = 0;
                            while got < buf.len() {
                                let n = f.read(&mut buf[got..])?;
                                if n == 0 {
                                    break;
                                }
                                got += n;
                            }
                            buf.truncate(got);
                            read_more(f, buf)
                        });
                        if let Ok(h) = here {
                            let _ = f.seek(SeekFrom::Start(h));
                        }
                        r
                    }
                    15 => {
                        let here = f.stream_position();
                        let r = f.seek(SeekFrom::Start(x as u64)).and_then(|_| f.write_all(b)).map(|()| Vec::new());
                        if let Ok(h) = here {
                            let _ = f.seek(SeekFrom::Start(h));
                        }
                        r
                    }
                    16 => f.sync_all().map(|()| Vec::new()),
                    17 => f.sync_data().map(|()| Vec::new()),
                    19 => f.metadata().map(|m| m.len().to_string().into_bytes()),
                    22 => {
                        let end = x.saturating_add(b_nums[0]).max(0) as u64;
                        f.metadata()
                            .and_then(|m| if m.len() < end { f.set_len(end) } else { Ok(()) })
                            .map(|()| Vec::new())
                    }
                    _ => return (8 * 10000, Vec::new()),
                };
                match r {
                    Ok(t) if binary || std::str::from_utf8(&t).is_ok() => (0, t),
                    Ok(_) => (7 * 10000, Vec::new()),
                    Err(e) => fail(e),
                }
            })
        }
        // A symbolic link at `a` to the path after the first byte of `b`.
        32 => {
            let text = b_text();
            let Some(target) = text.get(1..).filter(|t| !t.is_empty()) else { return (7 * 10000, Vec::new()) };
            #[cfg(unix)]
            let made = std::os::unix::fs::symlink(target, a);
            #[cfg(windows)]
            let made = if text.starts_with('d') {
                std::os::windows::fs::symlink_dir(target, a)
            } else {
                std::os::windows::fs::symlink_file(target, a)
            };
            done(made)
        }
        // The permission bits of `a`.
        33 => {
            let Ok(mode) = b_text().trim().parse::<u32>() else { return (7 * 10000, Vec::new()) };
            #[cfg(unix)]
            let set = {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(a, std::fs::Permissions::from_mode(mode & 0o7777))
            };
            #[cfg(not(unix))]
            let set = std::fs::metadata(a).and_then(|m| {
                let mut p = m.permissions();
                p.set_readonly(mode & 0o200 == 0);
                std::fs::set_permissions(a, p)
            });
            done(set)
        }
        20 => match std::fs::read_link(a) {
            Ok(p) => (0, p.to_string_lossy().into_owned().into_bytes()),
            Err(e) => fail(e),
        },
        21 => std::env::var(a).map_or((10000, Vec::new()), |v| (0, v.into_bytes())),
        28 => run_process(a, b),
        // The target: the interpreter runs the program where it is.
        29 => (0, host_target().as_bytes().to_vec()),
        // `perf.measure`'s costs: the interpreter keeps no allocator
        // counters, so every count is 0.
        81 => (0, vec!["0".repeat(20); 11].join(" ").into_bytes()),
        // A span that ended, for recordings, which the interpreter has none of.
        85 => (0, Vec::new()),
        // The processor's counters would be the interpreter's.
        84 => (0, b"- - - -\n0 - - - -\nthe interpreter does not count what a program costs the processor".to_vec()),
        // A program that records itself: nothing samples the interpreter.
        83 => (0, b"!the interpreter has no profiler\n".to_vec()),
        // Entropy for an unseeded generator: the standard library's
        // randomly keyed hasher, over the time.
        56 => {
            use std::hash::{BuildHasher, Hasher};
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()),
            );
            (0, (h.finish() >> 1).to_string().into_bytes())
        }
        30 => (0, std::thread::available_parallelism().map_or(1, |n| n.get()).to_string().into_bytes()),
        // The interpreter runs the program: its own path stands for it.
        26 => match std::env::current_exe() {
            Ok(p) => (0, p.to_string_lossy().into_owned().into_bytes()),
            Err(e) => fail(e),
        },
        31 => match std::env::current_dir() {
            Ok(p) => (0, p.to_string_lossy().into_owned().into_bytes()),
            Err(e) => fail(e),
        },
        // Whether a standard stream is a terminal; its size is not known
        // here.
        27 => {
            use std::io::IsTerminal;
            let yes = match a.split(' ').next().unwrap_or("") {
                "0" => std::io::stdin().is_terminal(),
                "1" => std::io::stdout().is_terminal(),
                "2" => std::io::stderr().is_terminal(),
                _ => false,
            };
            if yes { (0, b"0 0".to_vec()) } else { (10000, Vec::new()) }
        }
        _ => (8 * 10000, Vec::new()),
    }
}

/// `os.run` (op 28): the request in `a` as `LENGTH:TEXT` fields (see
/// the runtime's `process.rs`), `b` the standard input. Gives `STATUS
/// TIMED_OUT OUT_LEN ERR_LEN`, a line break, then the two outputs.
/// The machine the interpreter runs on, as `rustc` names targets (and
/// as the runtime's `os.target` does).
fn host_target() -> String {
    let arch = std::env::consts::ARCH;
    match std::env::consts::OS {
        "linux" if cfg!(target_env = "musl") => format!("{arch}-unknown-linux-musl"),
        "linux" => format!("{arch}-unknown-linux-gnu"),
        "macos" => format!("{arch}-apple-darwin"),
        "windows" if cfg!(target_env = "gnu") => format!("{arch}-pc-windows-gnu"),
        "windows" => format!("{arch}-pc-windows-msvc"),
        "freebsd" => format!("{arch}-unknown-freebsd"),
        os => format!("{arch}-unknown-{os}"),
    }
}

fn run_process(a: &str, b: &[u8]) -> (i64, Vec<u8>) {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    if a.contains('\0') {
        return (7 * 10000, Vec::new());
    }
    let mut rest = a.as_bytes();
    let mut field = || -> Option<String> {
        let colon = rest.iter().position(|c| *c == b':')?;
        let len: usize = std::str::from_utf8(&rest[..colon]).ok()?.parse().ok()?;
        let text = std::str::from_utf8(rest.get(colon + 1..colon + 1 + len)?).ok()?.to_string();
        rest = &rest[colon + 1 + len..];
        Some(text)
    };
    let parsed = (|| {
        let millis: i64 = field()?.parse().ok()?;
        // 1: an empty environment; 2: a group of its own.
        let flags: i64 = field()?.parse().ok()?;
        let (clear, group) = (flags & 1 != 0, flags & 2 != 0);
        let streams: i64 = field()?.parse().ok()?;
        let dir = field()?;
        let program = field()?;
        let n: usize = field()?.parse().ok()?;
        let args = (0..n).map(|_| field()).collect::<Option<Vec<_>>>()?;
        let n: usize = field()?.parse().ok()?;
        let env = (0..n).map(|_| field()).collect::<Option<Vec<_>>>()?;
        // Where the two outputs go, as the runtime reads it: 0 collected,
        // 1 inherited, 2 a file whose path ends the request.
        let (out, err) = match streams {
            0 => (0, 0),
            1 => (1, 1),
            10..=18 => ((streams - 10) % 3, (streams - 10) / 3),
            _ => return None,
        };
        let paths = if streams >= 10 { (field()?, field()?) } else { (String::new(), String::new()) };
        if (out == 2 && paths.0.is_empty()) || (err == 2 && paths.1.is_empty()) {
            return None;
        }
        Some((millis, clear, group, (out, err), paths, dir, program, args, env))
    })();
    let Some((millis, clear, group, streams, paths, dir, program, args, env)) = parsed else {
        return (7 * 10000, Vec::new());
    };
    let mut cmd = Command::new(&program);
    child::add_args(&mut cmd, &program, &args);
    if clear {
        cmd.env_clear();
    }
    child::own_group(&mut cmd, group);
    for e in &env {
        match e.split_once('=') {
            Some((k, v)) => cmd.env(k, v),
            None => cmd.env_remove(e),
        };
    }
    if !dir.is_empty() {
        cmd.current_dir(&dir);
    }
    cmd.stdin(if b.is_empty() { Stdio::null() } else { Stdio::piped() });
    let failure = |e: &std::io::Error| -> (i64, Vec<u8>) {
        let kind = match e.kind() {
            std::io::ErrorKind::NotFound => 1,
            std::io::ErrorKind::PermissionDenied => 2,
            _ => 9,
        };
        (kind * 10000 + i64::from(e.raw_os_error().unwrap_or(0)), Vec::new())
    };
    let to = |mode: i64, path: &str| -> Result<Stdio, (i64, Vec<u8>)> {
        Ok(match mode {
            0 => Stdio::piped(),
            1 => Stdio::inherit(),
            _ => Stdio::from(std::fs::File::create(path).map_err(|e| failure(&e))?),
        })
    };
    let out = match to(streams.0, &paths.0) {
        Ok(s) => s,
        Err(e) => return e,
    };
    let err = match to(streams.1, &paths.1) {
        Ok(s) => s,
        Err(e) => return e,
    };
    cmd.stdout(out).stderr(err);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let kind = match e.kind() {
                std::io::ErrorKind::NotFound => 1,
                std::io::ErrorKind::PermissionDenied => 2,
                // A missing directory, as the runtime reads it on Windows
                // (`ERROR_PATH_NOT_FOUND`, `ERROR_DIRECTORY`).
                _ if cfg!(windows) && matches!(e.raw_os_error(), Some(3 | 267)) => 1,
                _ => 9,
            };
            return (kind * 10000 + i64::from(e.raw_os_error().unwrap_or(0)), Vec::new());
        }
    };
    let input = b.to_vec();
    let feeder = child.stdin.take().map(|mut w| std::thread::spawn(move || drop(w.write_all(&input))));
    let reader = |r: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let mut r = r?;
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 65536];
            while let Ok(n) = r.read(&mut chunk) {
                if n == 0 || tx2.send(chunk[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        drop(tx);
        Some(rx)
    };
    let out_rx = reader(child.stdout.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let err_rx = reader(child.stderr.take().map(|r| Box::new(r) as Box<dyn Read + Send>));
    let deadline = (millis >= 0).then(|| Instant::now() + Duration::from_millis(millis as u64));
    let mut timed_out = false;
    let mut pause = Duration::from_micros(100);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {}
            Err(_) => break None,
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            child::kill_group(child.id(), group);
            let _ = child.kill();
            timed_out = true;
            break child.wait().ok();
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(10));
    };
    let grace = Instant::now() + Duration::from_secs(2);
    let drain = |rx: Option<std::sync::mpsc::Receiver<Vec<u8>>>| {
        let mut all = Vec::new();
        if let Some(rx) = rx {
            loop {
                let wait = if timed_out { grace.saturating_duration_since(Instant::now()) } else { Duration::MAX };
                match rx.recv_timeout(wait) {
                    Ok(chunk) => all.extend_from_slice(&chunk),
                    Err(_) => break,
                }
            }
        }
        String::from_utf8_lossy(&all).into_owned()
    };
    let (out, err) = (drain(out_rx), drain(err_rx));
    if let Some(f) = feeder
        && !timed_out
    {
        let _ = f.join();
    }
    let code = match status {
        Some(s) => {
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                s.code().map_or_else(|| -i64::from(s.signal().unwrap_or(0)), i64::from)
            }
            #[cfg(not(unix))]
            {
                i64::from(s.code().unwrap_or(1) as u32)
            }
        }
        None => -1,
    };
    let mut text = format!("{code} {} {} {}\n", u8::from(timed_out), out.len(), err.len()).into_bytes();
    text.extend_from_slice(out.as_bytes());
    text.extend_from_slice(err.as_bytes());
    (0, text)
}

thread_local! {
    /// The files a program opened with `fs.File`, by the number it holds.
    static OPEN_FILES: std::cell::RefCell<(std::collections::HashMap<i64, std::fs::File>, i64)> =
        std::cell::RefCell::new((std::collections::HashMap::new(), 2));
}

/// Where the pieces of `hay` between each `needle` start and end, as
/// `split` cuts them; the whole text when the needle is empty.
fn pieces(hay: &[u8], needle: &[u8]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let (mut done, mut i) = (0, 0);
    while !needle.is_empty() && i + needle.len() <= hay.len() {
        if hay[i..i + needle.len()] == *needle {
            out.push((done, i));
            i += needle.len();
            done = i;
        } else {
            i += 1;
        }
    }
    out.push((done, hay.len()));
    out
}
