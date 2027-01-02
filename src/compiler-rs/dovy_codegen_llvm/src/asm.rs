// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Running the LLVM toolchain, and the trace table of release builds.
//!
//! `clang` optimizes the IR and writes assembly. Before the assembly is
//! assembled, this module adds the table the runtime reads to print the
//! stack trace of a failure (the layout is the Cranelift backend's, see
//! its `trace` module): each function's address and size, its rows, which
//! say from which address on the code comes from which line and which
//! inlined call, and the inlined calls themselves. The rows and inlined
//! calls come from the DWARF LLVM writes (the `dwarf` module). Release
//! code has no handlers in the table, since its failures do not unwind:
//! they are returned.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::Command;

use dovy_codegen::{Error, Options, TRACE_TABLES_SYMBOL, Triple};
use dovy_mir::{Abi, Program};

/// Apple's clang moves cold code, such as a failure's, to functions of its
/// own (`NAME.cold.1`): the function it left then goes missing from stack
/// traces (chapter 9.6). Other builds of clang do not unless asked.
fn whole_functions(target: &str) -> &'static [&'static str] {
    if target.contains("-apple-") { &["-mllvm", "-hotcoldsplit-threshold=1000000"] } else { &[] }
}

/// On x86-64, a `min`, a `max` or an `if` between two numbers that LLVM made
/// a conditional move stays one. A pass of its own turns those of a loop back
/// into branches when it finds the loop waiting for them, without knowing
/// how the numbers fall: the rows of an edit distance then take 1.8 times as
/// long, a branch in three being mispredicted.
fn moves_kept(target: &str) -> &'static [&'static str] {
    if target.starts_with("x86_64") { &["-mllvm", "-x86-cmov-converter=false"] } else { &[] }
}

/// A function is written into its callers up to a size of 450, where LLVM
/// stops at 250: LLVM counts the code of each check's failure, which never
/// runs in a program that works, as much as the rest, and a check is a third
/// of the size of a small function of Dovy. Cold functions keep LLVM's limit,
/// and so does a module of `LARGE_IR` bytes of IR text or more: clang 18
/// would optimize the parts of a program that large for half as long again.
fn inlined(ir_bytes: usize) -> &'static [&'static str] {
    if ir_bytes < LARGE_IR { &["-mllvm", "-inline-threshold=450", "-mllvm", "-inlinecold-threshold=45"] } else { &[] }
}

const LARGE_IR: usize = 8 << 20;

/// The `clang` the backend runs: `DOVY_CLANG`, or `clang` on the `PATH`,
/// version 15 or later (opaque pointers).
pub fn find_clang() -> Result<PathBuf, Error> {
    find_clang_version().map(|(clang, _)| clang)
}

/// `find_clang`, with its major version when `--version` says it. Asked
/// once a process: every part of a release build and every backend call
/// would start `clang --version` again for the same answer.
pub(crate) fn find_clang_version() -> Result<(PathBuf, Option<u32>), Error> {
    /// The clang asked for, and the answer it gave.
    type Asked = (PathBuf, Result<(PathBuf, Option<u32>), String>);
    static FOUND: std::sync::Mutex<Vec<Asked>> = std::sync::Mutex::new(Vec::new());
    let clang = std::env::var_os("DOVY_CLANG").map_or_else(|| PathBuf::from("clang"), PathBuf::from);
    let mut found = FOUND.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, answer)) = found.iter().find(|(c, _)| *c == clang) {
        return answer.clone().map_err(Error);
    }
    let answer = ask_clang_version(clang.clone());
    found.push((clang, answer.clone().map_err(|e| e.0)));
    answer
}

fn ask_clang_version(clang: PathBuf) -> Result<(PathBuf, Option<u32>), Error> {
    let out = Command::new(&clang).arg("--version").output().map_err(|e| {
        Error(format!(
            "release builds need the LLVM toolchain: {} could not run ({e}); install clang 15 or later, or set DOVY_CLANG",
            clang.display()
        ))
    })?;
    let text = String::from_utf8_lossy(&out.stdout);
    let version = text
        .split_whitespace()
        .skip_while(|w| *w != "version")
        .nth(1)
        .and_then(|v| v.split('.').next())
        .and_then(|v| v.parse::<u32>().ok());
    match version {
        Some(v) if v >= 15 => Ok((clang, Some(v))),
        Some(v) => Err(Error(format!("release builds need clang 15 or later, and {} is {v}", clang.display()))),
        None => Ok((clang, None)),
    }
}

/// The clang flag for `--cpu`: `-march` names x86 processors and levels
/// and Arm architecture versions, `-mcpu` names Arm processors.
pub fn cpu_flag(cpu: Option<&str>, triple: &Triple) -> Vec<String> {
    let Some(cpu) = cpu else { return Vec::new() };
    let arm = matches!(triple.architecture, target_lexicon::Architecture::Aarch64(_));
    if !arm {
        return vec![format!("-march={cpu}")];
    }
    match cpu.strip_prefix("armv") {
        Some(v) if v.ends_with("-a") => vec![format!("-march=armv{v}")],
        Some(v) => vec![format!("-march=armv{v}-a")],
        None => vec![format!("-mcpu={cpu}")],
    }
}

/// The instructions for dot products of bytes that the target has with
/// `--cpu` (chapter 27.5), as clang reports them.
#[derive(Debug, Clone, Copy, Default)]
pub struct DotFeatures {
    /// x86 `vpdpbusd` on 512-bit vectors (AVX-512 VNNI).
    pub vnni512: bool,
    /// x86 `vpdpbusd` on 128-bit and 256-bit vectors (AVX-512 VNNI with
    /// VL, or AVX-VNNI).
    pub vnni256: bool,
    /// Arm `sdot`.
    pub sdot: bool,
    /// x86 integer arithmetic on 256-bit vectors.
    pub avx2: bool,
}

/// What clang defines for the target and `--cpu`; nothing if clang cannot
/// be asked, which only costs the faster instructions.
pub fn dot_features(cpu: Option<&str>, triple: &Triple) -> DotFeatures {
    let Ok(clang) = find_clang() else { return DotFeatures::default() };
    let mut command = Command::new(clang);
    command.args(["-target", &super::llvm_triple(triple), "-E", "-dM", "-x", "c"]).args(cpu_flag(cpu, triple));
    command.arg(if cfg!(windows) { "NUL" } else { "/dev/null" });
    let Ok(out) = command.stdin(std::process::Stdio::null()).output() else { return DotFeatures::default() };
    let text = String::from_utf8_lossy(&out.stdout);
    let has = |name: &str| text.lines().any(|l| l.split_whitespace().nth(1) == Some(name));
    let vnni = has("__AVX512VNNI__");
    DotFeatures {
        vnni512: vnni,
        vnni256: (vnni && has("__AVX512VL__")) || has("__AVXVNNI__"),
        sdot: has("__ARM_FEATURE_DOTPROD"),
        avx2: has("__AVX2__"),
    }
}

/// The instruction-set features of code built for `triple` and `cpu`, as
/// `Target.cpuHas` names them, from what clang defines; the target's
/// baseline if clang cannot be asked.
pub fn cpu_features(cpu: Option<&str>, triple: &Triple) -> Vec<String> {
    let arm = matches!(triple.architecture, target_lexicon::Architecture::Aarch64(_));
    let baseline: Vec<String> = if arm { vec!["neon".into(), "fma".into()] } else { vec!["sse".into(), "sse2".into()] };
    let Ok(clang) = find_clang() else { return baseline };
    let mut command = Command::new(clang);
    command.args(["-target", &super::llvm_triple(triple), "-E", "-dM", "-x", "c"]).args(cpu_flag(cpu, triple));
    command.arg(if cfg!(windows) { "NUL" } else { "/dev/null" });
    let Ok(out) = command.stdin(std::process::Stdio::null()).output() else { return baseline };
    let text = String::from_utf8_lossy(&out.stdout);
    let defined: std::collections::HashSet<&str> = text.lines().filter_map(|l| l.split_whitespace().nth(1)).collect();
    if defined.is_empty() {
        return baseline;
    }
    CPU_MACROS.iter().filter(|(m, _)| defined.contains(m)).map(|(_, name)| (*name).to_string()).collect()
}

/// clang's macro for each feature `Target.cpuHas` knows.
const CPU_MACROS: &[(&str, &str)] = &[
    ("__SSE__", "sse"),
    ("__SSE2__", "sse2"),
    ("__SSE3__", "sse3"),
    ("__SSSE3__", "ssse3"),
    ("__SSE4_1__", "sse4.1"),
    ("__SSE4_2__", "sse4.2"),
    ("__POPCNT__", "popcnt"),
    ("__AVX__", "avx"),
    ("__AVX2__", "avx2"),
    ("__FMA__", "fma"),
    ("__F16C__", "f16c"),
    ("__BMI2__", "bmi2"),
    ("__AVX512F__", "avx512f"),
    ("__AVX512BW__", "avx512bw"),
    ("__AVX512VL__", "avx512vl"),
    ("__AVX512VNNI__", "avx512vnni"),
    ("__AVX512BF16__", "avx512bf16"),
    ("__AVX512FP16__", "avx512fp16"),
    ("__AVXVNNI__", "avxvnni"),
    ("__AMX_TILE__", "amx"),
    ("__ARM_NEON", "neon"),
    ("__ARM_FEATURE_FMA", "fma"),
    ("__ARM_FEATURE_DOTPROD", "dotprod"),
    ("__ARM_FEATURE_FP16_VECTOR_ARITHMETIC", "fp16"),
    ("__ARM_FEATURE_BF16", "bf16"),
    ("__ARM_FEATURE_MATMUL_INT8", "i8mm"),
    ("__ARM_FEATURE_SVE", "sve"),
    ("__ARM_FEATURE_SVE2", "sve2"),
    ("__ARM_FEATURE_SME", "sme"),
];

/// The size of IR text from which a module is compiled to an object
/// directly instead of through assembly text (see `build`).
const DIRECT_IR: usize = 8 << 20;

/// Optimize `ir`, add the trace table, and assemble: the object's bytes.
pub fn build(program: &Program, ir: &str, triple: &Triple, options: &Options) -> Result<Vec<u8>, Error> {
    let release = options.opt == dovy_codegen::OptLevel::Release;
    let name = options.module_name.as_str();
    let clang = find_clang()?;
    let dir = scratch_dir(name)?;
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    let result = (|| {
        let ll = dir.join("module.ll");
        let s = dir.join("module.s");
        let with_table = dir.join("final.s");
        let obj = dir.join("module.o");
        // The profile names a module's internal functions after its source
        // file: the module's own name, not the scratch directory's, keeps
        // them matching between the recording build and the one using it.
        let source = match &options.part {
            Some(p) => format!("{clean}.{}", p.index),
            None => clean.clone(),
        };
        let ir = format!("source_filename = \"{source}\"\n{ir}");
        let direct = ir.len() >= std::env::var("DOVY_DIRECT_IR").ok().and_then(|v| v.parse().ok()).unwrap_or(DIRECT_IR);
        std::fs::write(&ll, &ir).map_err(|e| Error(format!("cannot write {}: {e}", ll.display())))?;
        let target = super::llvm_triple(triple);
        let record = dir.join("remarks.yaml");
        let cpu = cpu_flag(options.cpu.as_deref(), triple);
        // COFF objects carry the time they were written unless told not
        // to: leave it out, so that a build gives the same bytes each time.
        let stamp: &[&str] = if triple.operating_system == target_lexicon::OperatingSystem::Windows {
            &["-mno-incremental-linker-compatible"]
        } else {
            &[]
        };
        if super::is_board(triple) {
            // As for a page: no trace table, and size first. Floats are
            // computed by functions, so the code runs with or without a
            // floating-point unit.
            let level = if release { "-Oz" } else { "-O1" };
            // A Cortex-M0 reads and writes 32 bits in one step, which LLVM
            // calls a function for unless told.
            // The same goes for a RISC-V with no atomic instructions.
            let own: &[&str] = if matches!(
                triple.architecture,
                target_lexicon::Architecture::Riscv32(target_lexicon::Riscv32Architecture::Riscv32imc)
            ) {
                &["-march=rv32imc", "-mabi=ilp32", "-Xclang", "-target-feature", "-Xclang", "+forced-atomics"]
            } else if target.starts_with("riscv32") {
                &["-march=rv32imac", "-mabi=ilp32"]
            } else if target.starts_with("thumbv6m") {
                &["-mfloat-abi=soft", "-Xclang", "-target-feature", "-Xclang", "+atomics-32"]
            } else {
                &["-mfloat-abi=soft"]
            };
            run(Command::new(&clang)
                .args(["-target", &target, "-ffunction-sections", "-fdata-sections"])
                .args(own)
                .args(["-x", "ir", "-c", level])
                .arg(&ll)
                .arg("-o")
                .arg(&obj))?;
            return std::fs::read(&obj).map_err(|e| Error(format!("cannot read {}: {e}", obj.display())));
        }
        if super::is_wasm(triple) {
            // No frames to walk, so no trace table: the object as clang
            // gives it. A page is downloaded before it runs, so a release
            // is optimized for size first. The features are those every
            // engine has had since 2023: vectors and the memory copy.
            let level = if release { "-Oz" } else { "-O1" };
            run(Command::new(&clang)
                .args([
                    "-target",
                    &target,
                    "-msimd128",
                    "-mbulk-memory",
                    "-mnontrapping-fptoint",
                    "-x",
                    "ir",
                    "-c",
                    level,
                ])
                .arg(&ll)
                .arg("-o")
                .arg(&obj))?;
            return std::fs::read(&obj).map_err(|e| Error(format!("cannot read {}: {e}", obj.display())));
        }
        let mut optimize = Command::new(&clang);
        optimize.args(["-target", &target, "-x", "ir", "-S", if release { "-O3" } else { "-O1" }]);
        optimize.args(whole_functions(&target));
        optimize.args(moves_kept(&target));
        if release {
            optimize.args(inlined(ir.len()));
        }
        optimize.args(&cpu);
        match &options.profile {
            dovy_codegen::Profile::None => {}
            dovy_codegen::Profile::Record(dir) => {
                optimize.arg(format!("-fprofile-generate={}", dir.display()));
            }
            dovy_codegen::Profile::Use(data) => {
                optimize.arg(format!("-fprofile-use={}", data.display()));
            }
            dovy_codegen::Profile::Samples { data, .. } => {
                // The code of a line is told apart as the profile does
                // (`sampled.rs`), not as LLVM would. And what was not seen
                // is worked out from all that was, as a flow: the samples
                // of a block alone do not add up with those around it.
                optimize.arg(format!("-fprofile-sample-use={}", data.display()));
                optimize.args(["-mllvm", "-no-discriminators", "-mllvm", "-sample-profile-use-profi"]);
            }
        }
        if options.explain.is_some() {
            optimize
                .arg("-fsave-optimization-record=yaml")
                .arg(format!("-foptimization-record-file={}", record.display()));
        }
        // What the optimizer leaves in loops (chapter 27.4) is read from
        // the optimized IR: the module is optimized to IR, then compiled
        // with the optimizer off, which gives the same code as one step.
        let hot = release && program.functions.iter().any(|f| f.hot);
        let profiled =
            release && matches!(options.profile, dovy_codegen::Profile::Use(_) | dovy_codegen::Profile::Samples { .. });
        let analyze = options.explain.is_some() || hot || profiled;
        // A large module goes from IR to an object without assembly text:
        // clang 18's assembler takes time that grows with the square of a
        // function's size to read the DWARF range lists of text it wrote
        // (60 s for one part of 25 MB, which clang writes as an object in
        // 11 s).
        let optimized = dir.join("optimized.ll");
        let codegen = |input: &std::path::Path, object: bool, out: &std::path::Path| {
            let mut c = Command::new(&clang);
            c.args([
                "-target",
                &target,
                "-x",
                "ir",
                if object { "-c" } else { "-S" },
                if release { "-O3" } else { "-O1" },
            ])
            .args(moves_kept(&target))
            .args(&cpu)
            .args(stamp)
            .args(["-Xclang", "-disable-llvm-passes"])
            .arg(input)
            .arg("-o")
            .arg(out);
            run(&mut c)
        };
        let warnings = if analyze || direct {
            let w = run(optimize.arg("-emit-llvm").arg(&ll).arg("-o").arg(&optimized))?;
            if !direct {
                codegen(&optimized, false, &s)?;
            }
            w
        } else {
            run(optimize.arg(&ll).arg("-o").arg(&s))?
        };
        if matches!(options.profile, dovy_codegen::Profile::Use(_)) {
            stale_profile_warning(&warnings);
        }
        let residues = if analyze {
            let text = std::fs::read_to_string(&optimized)
                .map_err(|e| Error(format!("cannot read {}: {e}", optimized.display())))?;
            // The IR's file names, compared as paths: on Windows a verbatim
            // `\\?\` prefix, the separator and the case may differ.
            let key = super::residue::path_key;
            let own_file = |f: &str| {
                let k = key(f);
                program.files.iter().find(|p| key(&p.path) == k && p.display != "<prelude>")
            };
            let seen = match &options.profile {
                dovy_codegen::Profile::Samples { hot, .. } => Some(hot),
                _ => None,
            };
            let mut found = super::residue::find(&text, &|f: &str| own_file(f).is_some(), seen);
            for r in &mut found {
                if let Some(p) = own_file(&r.file) {
                    r.file = p.path.clone();
                }
            }
            found
        } else {
            Vec::new()
        };
        if release {
            super::explain::hot_loop_warnings(program, &residues);
        }
        if let Some(path) = &options.explain {
            let yaml = std::fs::read_to_string(&record).unwrap_or_default();
            let report = super::explain::report(program, &yaml, &residues, name);
            std::fs::write(path, report).map_err(|e| Error(format!("cannot write {}: {e}", path.display())))?;
        }
        let darwin = triple.operating_system.is_like_darwin();
        // Compile once to read back what LLVM's debug information says
        // about the code, then again with the table that says it to the
        // runtime. The table is a section of its own at the end, so the
        // code is the same in both objects.
        let first = dir.join("first.o");
        if direct {
            codegen(&optimized, true, &first)?;
        } else {
            // The assembler takes `--cpu` too: an Arm assembler refuses
            // instructions such as `sdot` that the base architecture lacks.
            run(Command::new(&clang)
                .args(["-target", &target, "-c"])
                .args(&cpu)
                .args(stamp)
                .arg(&s)
                .arg("-o")
                .arg(&first))?;
        }
        let bytes = std::fs::read(&first).map_err(|e| Error(format!("cannot read {}: {e}", first.display())))?;
        let info = super::dwarf::read(program, &bytes)?;
        let tables: Vec<String> =
            (0..options.part.as_ref().map_or(1, |p| p.count)).map(dovy_codegen::table_symbol).collect();
        let list = options.primary().then_some(&tables[..]);
        let coff = triple.operating_system == target_lexicon::OperatingSystem::Windows;
        let built = dovy_codegen::built(dovy_codegen::BUILT_LLVM, options.opt);
        let table = table(program, &info, darwin, coff, &options.table_symbol(), list, built);
        // The table in an object of its own, joined to the code's: the
        // code is compiled once, not again with the table.
        if let Some(bytes) = joined(&clang, &target, &first, &bytes, &table, &info, &dir, triple) {
            return Ok(bytes);
        }
        if direct {
            // The table goes in as module-level assembly, which the
            // assembler reads alone; the code is compiled from the same IR
            // with the same options, so it is the same code.
            let mut text = std::fs::read_to_string(&optimized)
                .map_err(|e| Error(format!("cannot read {}: {e}", optimized.display())))?;
            text.push('\n');
            for line in table.lines() {
                text += "module asm \"";
                for b in line.bytes() {
                    if b == b'"' || b == b'\\' || !(0x20..0x7f).contains(&b) {
                        let _ = write!(text, "\\{b:02X}");
                    } else {
                        text.push(b as char);
                    }
                }
                text += "\"\n";
            }
            let with_table = dir.join("final.ll");
            std::fs::write(&with_table, text)
                .map_err(|e| Error(format!("cannot write {}: {e}", with_table.display())))?;
            codegen(&with_table, true, &obj)?;
        } else {
            let text = std::fs::read_to_string(&s).map_err(|e| Error(format!("cannot read {}: {e}", s.display())))?;
            let text = text + &table;
            std::fs::write(&with_table, text)
                .map_err(|e| Error(format!("cannot write {}: {e}", with_table.display())))?;
            run(Command::new(&clang)
                .args(["-target", &target, "-c"])
                .args(&cpu)
                .args(stamp)
                .arg(&with_table)
                .arg("-o")
                .arg(&obj))?;
        }
        std::fs::read(&obj).map_err(|e| Error(format!("cannot read {}: {e}", obj.display())))
    })();
    if std::env::var_os("DOVY_KEEP_LLVM").is_none() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    result
}

/// The object `first` with the trace table `table` added as an object of
/// its own, joined to it by a relocatable link, or `None` when that cannot
/// be done here, and the table goes in by compiling the code again with
/// it. Compiling a large part's code takes most of a release build (two
/// thirds of it when done twice), and the code is the same either way.
/// The table's object names the functions by symbol, so every function it
/// names must be a global symbol of `first` (a clone LLVM made, such as
/// `f.constprop.0`, is local to it). Only for ELF objects of the machine
/// the build runs on, linked by `cc -r` (`DOVY_LINKER`), as mixed builds
/// combine their objects; `DOVY_TABLE_JOIN=0` turns it off.
#[allow(clippy::too_many_arguments)]
fn joined(
    clang: &std::path::Path,
    target: &str,
    first: &std::path::Path,
    first_bytes: &[u8],
    table: &str,
    info: &super::dwarf::Info,
    dir: &std::path::Path,
    triple: &Triple,
) -> Option<Vec<u8>> {
    use object::{Object, ObjectSymbol};
    if std::env::var_os("DOVY_TABLE_JOIN").is_some_and(|v| v == "0") {
        return None;
    }
    if triple.binary_format != target_lexicon::BinaryFormat::Elf || *triple != Triple::host() {
        return None;
    }
    let file = object::File::parse(first_bytes).ok()?;
    let globals: std::collections::HashSet<&str> =
        file.symbols().filter(|s| s.is_global() && s.is_definition()).filter_map(|s| s.name().ok()).collect();
    if !info.codes.iter().all(|c| globals.contains(c.symbol.as_str())) {
        return None;
    }
    let source = dir.join("table.s");
    let object = dir.join("table.o");
    let out = dir.join("joined.o");
    std::fs::write(&source, table).ok()?;
    run(Command::new(clang).args(["-target", target, "-c"]).arg(&source).arg("-o").arg(&object)).ok()?;
    let linker = std::env::var("DOVY_LINKER").unwrap_or_else(|_| "cc".to_string());
    let status =
        Command::new(linker).args(["-nostdlib", "-r"]).arg(first).arg(&object).arg("-o").arg(&out).output().ok()?;
    if !status.status.success() {
        return None;
    }
    std::fs::read(&out).ok()
}

fn scratch_dir(name: &str) -> Result<PathBuf, Error> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let dir = std::env::temp_dir().join(format!(
        "dovy-llvm-{clean}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).map_err(|e| Error(format!("cannot create {}: {e}", dir.display())))?;
    Ok(dir)
}

/// Say once when the profile no longer fits the code: functions whose
/// control flow changed since the recording are optimized without it.
fn stale_profile_warning(warnings: &str) {
    let stale: Vec<&str> = warnings
        .lines()
        .filter(|l| l.contains("profile-instr-out-of-date") || l.contains("control flow change"))
        .collect();
    if !stale.is_empty() {
        eprintln!(
            "warning: the profile is out of date for {}, optimized without it; record it again with `--pgo record`",
            if stale.len() == 1 { "1 function".to_string() } else { format!("{} functions", stale.len()) }
        );
    }
}

/// Run a tool of the toolchain: its warnings (standard error) when it
/// succeeds.
fn run(cmd: &mut Command) -> Result<String, Error> {
    let shown = format!("{cmd:?}");
    let out = cmd.output().map_err(|e| Error(format!("cannot run {shown}: {e}")))?;
    if !out.status.success() {
        return Err(Error(format!(
            "the LLVM toolchain failed\n  command: {shown}\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )));
    }
    Ok(String::from_utf8_lossy(&out.stderr).into_owned())
}

/// A symbol as the assembly spells it, quoted.
fn quoted(symbol: &str, darwin: bool) -> String {
    let mut out = String::from("\"");
    if darwin {
        out.push('_');
    }
    for c in symbol.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The trace table, as assembly.
fn table(
    program: &Program,
    info: &super::dwarf::Info,
    darwin: bool,
    coff: bool,
    symbol: &str,
    list: Option<&[String]>,
    built: usize,
) -> String {
    const HEADER: usize = 32;
    const FUNCTION: usize = 40;
    const FILE: usize = 8;
    const ROW: usize = 16;
    const INLINE: usize = 16;
    let mut names: Vec<u8> = Vec::new();
    let mut name = |s: &str| {
        let off = names.len();
        names.extend_from_slice(s.as_bytes());
        (off, s.len())
    };
    // The first table names every function, in order: a failure gives the
    // runtime its function's number. Another part's table has only those
    // whose code it holds and those inlined there.
    let whole = list.is_some();
    let by_symbol: HashMap<&str, usize> =
        program.functions.iter().enumerate().map(|(i, f)| (f.symbol.as_str(), i)).collect();
    let function_of = |symbol: &str| {
        by_symbol.get(symbol).or_else(|| by_symbol.get(symbol.split('.').next().unwrap_or(symbol))).copied()
    };
    let mut listed = vec![whole; program.functions.len()];
    for f in info.codes.iter().filter_map(|c| function_of(&c.symbol)) {
        listed[f] = true;
    }
    for f in info.inlined.iter().filter_map(|i| i.function) {
        listed[f] = true;
    }
    // Glue the runtime calls has no name, so traces leave it out; a drop
    // function's tells the runtime which type it is of.
    let func_names: Vec<(usize, usize)> = program
        .functions
        .iter()
        .zip(&listed)
        .map(
            |(f, listed)| {
                if !listed || f.abi == Abi::C && !f.name.starts_with("drop ") { (0, 0) } else { name(&f.name) }
            },
        )
        .collect();
    let file_names: Vec<(usize, usize)> = program.table_files().iter().map(|f| name(f)).collect();

    // One entry per MIR function listed, in order; then one without a name, for
    // inlined functions the debug information does not name; then one per
    // other piece of code: a clone LLVM made (`f.constprop.0`, named as
    // `f`), or code with no MIR function (`dovy_entry`, whose name traces
    // leave out but whose inlined calls they show).
    let mut number = vec![0; program.functions.len()];
    let mut entries: Vec<((usize, usize), Option<&super::dwarf::Code>)> = Vec::new();
    for (f, name) in func_names.iter().enumerate().filter(|(f, _)| listed[*f]) {
        number[f] = entries.len();
        entries.push((*name, None));
    }
    let nameless = entries.len();
    entries.push(((0, 0), None));
    for c in &info.codes {
        match by_symbol.get(c.symbol.as_str()) {
            Some(&f) if entries[number[f]].1.is_none() => entries[number[f]].1 = Some(c),
            _ => entries.push((function_of(&c.symbol).map_or((0, 0), |f| func_names[f]), Some(c))),
        }
    }
    let n = entries.len();
    let files_off = HEADER + n * FUNCTION;
    let rows_off = files_off + file_names.len() * FILE;
    let total_rows: usize = entries.iter().filter_map(|e| e.1).map(|c| c.rows.len()).sum();
    let inlines_off = rows_off + total_rows * ROW;
    let names_off = inlines_off + info.inlined.len() * INLINE;
    // On ELF, just before the table: for each section of the code, which
    // the linker keeps in one piece, its first and its last piece of code by
    // address, from which the runtime knows where the code lies without
    // reading the entries.
    let mut ends: Vec<(usize, usize, usize)> = Vec::new();
    if !darwin && !coff {
        for (i, c) in entries.iter().enumerate().filter_map(|(i, e)| Some((i, e.1?))) {
            let at = |i: usize| entries[i].1.map_or((0, 0), |c| (c.start, c.start + c.size));
            match ends.iter_mut().find(|e| e.0 == c.section) {
                Some(e) => {
                    if c.start < at(e.1).0 {
                        e.1 = i;
                    }
                    if c.start + c.size > at(e.2).1 {
                        e.2 = i;
                    }
                }
                None => ends.push((c.section, i, i)),
            }
        }
    }

    let mut out = String::new();
    if darwin {
        out += "\t.section\t__DATA,__const\n";
    } else if coff {
        out += "\t.section\t.rdata$dovy_trace_table,\"dr\"\n";
    } else {
        out += "\t.section\t.data.rel.ro.dovy_trace_table,\"aw\",@progbits\n";
    }
    // On ELF an address is written as its distance from its entry, which
    // the entry's last word says: an absolute one is a relocation, for
    // which the loader writes to the page of every entry as the program
    // starts. A library's exported function may be another's by then, and
    // `dovy_entry` is found by its name: theirs stay absolute.
    let exported: std::collections::HashSet<usize> = program.exports.iter().map(|e| e.func.0 as usize).collect();
    let near = |symbol: &str| !darwin && !coff && function_of(symbol).is_some_and(|f| !exported.contains(&f));
    out += "\t.p2align\t3\n";
    for c in ends.iter().flat_map(|(_, low, high)| [*low, *high]).filter_map(|i| entries[i].1) {
        let near = near(&c.symbol);
        let from = if near { "-." } else { "" };
        let _ = writeln!(out, "\t.quad\t{}{from}", quoted(&c.symbol, darwin));
        let _ = writeln!(out, "\t.long\t{}\n\t.long\t{}", c.size, usize::from(near));
    }
    let sym = quoted(symbol, darwin);
    let _ = writeln!(out, "\t.globl\t{sym}\n{sym}:");
    for v in [n, file_names.len(), files_off, rows_off, names_off, ends.len() * 2, inlines_off, built] {
        let _ = writeln!(out, "\t.long\t{v}");
    }
    let mut first_row = 0;
    for ((name_off, name_len), code) in &entries {
        match code {
            Some(c) => {
                let near = near(&c.symbol);
                let from = if near { "-." } else { "" };
                let _ = writeln!(out, "\t.quad\t{}{from}", quoted(&c.symbol, darwin));
                // A part LLVM split off as cold (`f.cold.1`) runs in a frame
                // of its own, called from its function: traces fold the two.
                let cold = usize::from(c.symbol.contains(".cold."));
                for v in [c.size as usize, *name_off, *name_len, first_row, c.rows.len(), cold, 0, usize::from(near)] {
                    let _ = writeln!(out, "\t.long\t{v}");
                }
                first_row += c.rows.len();
            }
            None => {
                let _ = writeln!(out, "\t.quad\t0");
                for v in [0, *name_off, *name_len, first_row, 0, 0, 0, 0] {
                    let _ = writeln!(out, "\t.long\t{v}");
                }
            }
        }
    }
    for (off, len) in &file_names {
        let _ = writeln!(out, "\t.long\t{off}\n\t.long\t{len}");
    }
    for c in entries.iter().filter_map(|e| e.1) {
        for (offset, file, line, inline) in &c.rows {
            let _ = writeln!(out, "\t.long\t{offset}\n\t.long\t{file}\n\t.long\t{line}\n\t.long\t{inline}");
        }
    }
    for i in &info.inlined {
        let function = i.function.map_or(nameless, |f| number[f]);
        let _ = writeln!(out, "\t.long\t{function}\n\t.long\t{}\n\t.long\t{}\n\t.long\t{}", i.file, i.line, i.parent);
    }
    if !names.is_empty() {
        out += "\t.ascii\t\"";
        for b in &names {
            if b.is_ascii_alphanumeric() || b" .,_-<>()[]$:/".contains(b) {
                out.push(*b as char);
            } else {
                let _ = write!(out, "\\{b:03o}");
            }
        }
        out += "\"\n";
    }
    if let Some(list) = list {
        // The list the runtime reads: each part's table, then null.
        let sym = quoted(TRACE_TABLES_SYMBOL, darwin);
        let _ = writeln!(out, "\t.p2align\t3\n\t.globl\t{sym}\n{sym}:");
        for t in list {
            let _ = writeln!(out, "\t.quad\t{}", quoted(t, darwin));
        }
        out += "\t.quad\t0\n";
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{LARGE_IR, inlined};

    #[test]
    fn a_large_module_keeps_the_limit_of_llvm() {
        assert!(inlined(LARGE_IR - 1).contains(&"-inline-threshold=450"));
        assert!(inlined(LARGE_IR).is_empty());
    }
}
