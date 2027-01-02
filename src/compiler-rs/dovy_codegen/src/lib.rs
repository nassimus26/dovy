// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The backend interface (chapter 21.8): every backend turns the same MIR,
//! after the ownership passes and the MIR verifier, into an object file
//! that links with the runtime and with the objects of the other backends.
//!
//! A backend keeps every decision MIR made (evaluation order, checks and
//! their messages, reference counts, layouts), emits the preemption polls
//! MIR asks for, keeps frame pointers for stack traces, and says what it
//! supports, so that a build it cannot do fails with a clear error instead
//! of wrong code.
//!
//! What the backends share lives here too: how the platform's C convention
//! passes `@Layout(C)` values ([`cabi`]).

pub mod cabi;

pub use target_lexicon::Triple;

use dovy_mir::Program;

/// Why a backend could not compile a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// How hard a backend optimizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OptLevel {
    /// Dev builds: compile fast, keep every variable where the debugger
    /// finds it.
    #[default]
    Dev,
    /// Release builds: optimize fully.
    Release,
}

/// What one compilation is asked for.
#[derive(Debug, Clone)]
pub struct Options {
    /// The target; the machine the compiler runs on when `None`.
    pub target: Option<Triple>,
    /// The name of the module, as the object file records it.
    pub module_name: String,
    pub opt: OptLevel,
    /// For a mixed build, the part of the program this object holds; the
    /// whole program when `None`.
    pub part: Option<Part>,
    /// Where to write the `--explain` report (chapter 27.3): what the
    /// optimizer did, by source line. Only the LLVM backend writes one.
    pub explain: Option<std::path::PathBuf>,
    /// Profile-guided optimization (chapter 27.3); only the LLVM backend
    /// uses it.
    pub profile: Profile,
    /// Where a backend may keep compiled functions between builds
    /// (`object(instance)`, chapter 21.3); nothing is kept when `None`.
    pub cache: Option<std::path::PathBuf>,
    /// The instruction-set baseline of `--cpu` (chapter 23.4): `native`, a
    /// named level such as `x86-64-v3` or `armv9`, or a processor's name.
    /// The target's own baseline when `None`. Only the LLVM backend uses it.
    pub cpu: Option<String>,
    /// Live reload of changed functions into the running program
    /// (chapter 30.8); `Hot::Off` for every other build.
    pub hot: Hot,
}

/// How a dev build takes part in live reload (30.8). The running program
/// is built with `Exports`; each change it can take is built as a
/// `Patch`, a shared library holding only the functions that changed or
/// are new, which the program loads and jumps to from the old functions'
/// entries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Hot {
    #[default]
    Off,
    /// Every function and every shared item (globals, method tables, type
    /// descriptors) is exported under its name, for patches to bind to;
    /// the list of trace tables has `HOT_TABLE_SLOTS` empty slots, which
    /// loaded patches fill with theirs.
    Exports,
    /// Patch `n`: the functions `part` holds, each defined as
    /// `hot_symbol(symbol, n)`; the rest imported under the name
    /// `imports` gives for their symbol (an earlier patch's), or under
    /// their symbol. The shared items are those `shared` names, by kind and
    /// index; the patch defines the others, new to the program.
    Patch {
        n: u32,
        imports: std::collections::HashMap<String, String>,
        shared: std::collections::HashMap<(Shared, usize), String>,
        /// Per constant of the program, whether the patch's functions use
        /// it: it holds no other.
        data: Vec<bool>,
    },
}

/// The slot a hot program's or a patch's function `name` is called
/// through once a patch replaces it.
pub fn hot_slot(name: &str) -> String {
    format!("{name}$slot")
}

/// The empty slots of a hot program's list of trace tables.
pub const HOT_TABLE_SLOTS: usize = 256;

/// The name patch `n` defines function `symbol` under.
pub fn hot_symbol(symbol: &str, n: u32) -> String {
    format!("{symbol}$hot{n}")
}

/// What a release build does with execution profiles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    #[default]
    None,
    /// Instrument the code: the program writes its profile into this
    /// directory when it exits.
    Record(std::path::PathBuf),
    /// Optimize with this merged profile (`.profdata`).
    Use(std::path::PathBuf),
}

impl Options {
    pub fn new(module_name: &str) -> Options {
        Options {
            target: None,
            module_name: module_name.to_string(),
            opt: OptLevel::Dev,
            part: None,
            explain: None,
            profile: Profile::None,
            cache: None,
            cpu: None,
            hot: Hot::Off,
        }
    }

    /// Whether this object holds the code of function `f`.
    pub fn holds(&self, f: usize) -> bool {
        self.part.as_ref().is_none_or(|p| p.functions[f])
    }

    /// Whether this object holds the program's shared data and entry
    /// points: in a whole build, and in the first part of a mixed one.
    pub fn primary(&self) -> bool {
        self.part.as_ref().is_none_or(|p| p.index == 0)
    }

    /// The symbol of this object's trace table.
    pub fn table_symbol(&self) -> String {
        if let Hot::Patch { n, .. } = &self.hot {
            return format!("{TRACE_TABLE_SYMBOL}$hot{n}");
        }
        match &self.part {
            Some(p) => table_symbol(p.index),
            None => table_symbol(0),
        }
    }
}

/// One object of a mixed build (chapter 21.8): the program is split
/// between backends by function, and their objects are linked together.
/// They call each other directly, since both backends use one calling
/// convention. The first part holds what must exist once: the globals,
/// type information and method tables, which the others refer to by name
/// ([`shared_symbol`]), the entry points, and the list of every part's
/// trace table ([`TRACE_TABLES_SYMBOL`]).
#[derive(Debug, Clone)]
pub struct Part {
    /// Its index; 0 for the first.
    pub index: usize,
    /// How many parts the build has.
    pub count: usize,
    /// Per function of the program: whether this part compiles it. The
    /// others it only declares.
    pub functions: Vec<bool>,
    /// Whether every part is compiled by the release backend, which then
    /// copies small functions of the other parts for its inliner: a
    /// release build split across cores, not a mixed one.
    pub all_release: bool,
}

/// What shared data is, for [`shared_symbol`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shared {
    Global,
    VTable,
    TypeInfo,
}

/// The symbol of shared data in a mixed build, defined by the first part
/// with hidden visibility.
pub fn shared_symbol(kind: Shared, index: usize) -> String {
    let k = match kind {
        Shared::Global => "g",
        Shared::VTable => "vt",
        Shared::TypeInfo => "ti",
    };
    format!("dovy${k}${index}")
}

/// The symbol of part `index`'s trace table.
pub fn table_symbol(index: usize) -> String {
    if index == 0 { TRACE_TABLE_SYMBOL.to_string() } else { format!("{TRACE_TABLE_SYMBOL}${index}") }
}

/// The list the runtime reads the trace tables from: each part's table,
/// then null. The first part (or the only object) defines it.
pub const TRACE_TABLES_SYMBOL: &str = "dovy_trace_tables";

/// What a backend can compile, so that a build asks only for what it has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    /// The architectures it generates code for, as `target_lexicon` names
    /// them (`x86_64`, `aarch64`).
    pub architectures: Vec<&'static str>,
    /// Whether it optimizes for release builds.
    pub optimizes: bool,
}

/// A code generator.
pub trait Backend {
    /// Its name, as `dovy build --backend` and error messages give it.
    fn name(&self) -> &'static str;

    fn capabilities(&self) -> Capabilities;

    /// Compile `program` to the bytes of a relocatable object file.
    fn compile(&self, program: &Program, options: &Options) -> Result<Vec<u8>, Error>;

    /// Fail clearly when this backend cannot build for `target`.
    fn check_target(&self, target: &Triple) -> Result<(), Error> {
        let arch = target.architecture.to_string();
        if self.capabilities().architectures.iter().any(|a| arch == *a) {
            Ok(())
        } else {
            Err(Error(format!("the {} backend does not generate code for {target}", self.name())))
        }
    }
}

/// The C convention of `triple`, for [`cabi::plan`].
pub fn c_arch(triple: &Triple) -> cabi::Arch {
    match triple.architecture {
        target_lexicon::Architecture::Aarch64(_) => {
            cabi::Arch::Aapcs64 { apple: triple.operating_system.is_like_darwin() }
        }
        _ if triple.operating_system == target_lexicon::OperatingSystem::Windows => cabi::Arch::Win64,
        _ => cabi::Arch::SysV64,
    }
}

/// The bytes of a stack that compiled code checks (chapter 9.6): a power
/// of two, and every such stack starts at a multiple of it, so the low
/// bits of an address in a stack are the bytes left under it. The runtime
/// has the same numbers (`fiber.rs`).
pub const STACK_SIZE: u64 = 8 * 1024 * 1024;

/// The bytes a function leaves free under its frame: for the runtime's
/// functions, which check nothing.
pub const STACK_ROOM: u64 = 64 * 1024;

/// A frame of at least this many bytes is counted in what its function
/// asks for; a smaller one fits in [`STACK_ROOM`] with room to spare.
pub const STACK_FRAME: u64 = 4 * 1024;

/// Whether functions compiled for `triple` check their stack: where the
/// runtime lays stacks out for it.
pub fn stack_checked(triple: &Triple) -> bool {
    triple.operating_system != target_lexicon::OperatingSystem::Windows
        && matches!(
            triple.architecture,
            target_lexicon::Architecture::X86_64 | target_lexicon::Architecture::Aarch64(_)
        )
}

/// The function the runtime's `main` calls, which runs `fun main`.
pub const ENTRY_SYMBOL: &str = "dovy_entry";

/// Where a list block's elements start on a 64-bit target: after its
/// header (count and type) and its length and capacity, as the runtime's
/// `LIST_HEAD`. The atomic operations of the lock-free collections
/// address elements from it (chapter 28.4).
pub const LIST_HEAD: i64 = 32;

/// The runtime's preemption flag (chapter 11.1).
pub const PREEMPT_SYMBOL: &str = "dovy_rt_preempt";

/// The symbol the runtime looks the trace table up by: see the Cranelift
/// backend's `trace` module for its layout.
pub const TRACE_TABLE_SYMBOL: &str = "dovy_trace_table";

/// How an object was built, in the last word of its trace table's header,
/// for `runtime.stats()` (chapter 20.10): the backend ([`BUILT_CRANELIFT`],
/// [`BUILT_LLVM`]; 3 is dovyc's own code generator), and
/// [`BUILT_RELEASE`] added in a release build. 0 when unknown. The
/// settings of the flight recorder follow ([`set_recorder`]).
pub fn built(backend: usize, opt: OptLevel) -> usize {
    let recorder = RECORDER.load(std::sync::atomic::Ordering::Relaxed) as usize;
    backend + if opt == OptLevel::Release { BUILT_RELEASE } else { 0 } + (recorder << 8)
}

/// `[profile] flight-recorder` of the project being built (chapter 20.9),
/// from the ninth bit of [`built`]; see `dovy_pkg::manifest::Recorder`.
static RECORDER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn set_recorder(settings: u32) {
    RECORDER.store(settings, std::sync::atomic::Ordering::Relaxed);
}

pub fn recorder() -> u32 {
    RECORDER.load(std::sync::atomic::Ordering::Relaxed)
}

/// The runtime function a program's `main` enters through: one built with
/// `[profile] monitor = false` (the twelfth bit of [`recorder`], as
/// `dovy_pkg::manifest::MONITOR_OFF`) enters through a name that leaves
/// out what answers `dovy monitor` and `dovy profile` (chapter 20.6).
/// `closed` is for a program of Dovy code alone (chapter 10.4).
pub fn runtime_main(closed: bool) -> &'static str {
    match (closed, recorder() & 1 << 11 != 0) {
        (false, false) => "dovy_rt_main",
        (true, false) => "dovy_rt_main_closed",
        (false, true) => "dovy_rt_main_bare",
        (true, true) => "dovy_rt_main_closed_bare",
    }
}

/// Whether the program is built for a recorded run (chapter 33.4).
pub use dovy_mir::{recorded_build, set_patched_build, set_recorded_build};

pub const BUILT_CRANELIFT: usize = 1;
pub const BUILT_LLVM: usize = 2;
pub const BUILT_RELEASE: usize = 16;
