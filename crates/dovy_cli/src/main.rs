// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `dovy` command (chapter 18).

mod cbuild;
mod cimport;
mod clib;
mod dap;
mod deps;
mod diag;
mod fmt;
mod link;
mod project;
mod targets;
mod test;

use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Dovy: build, run and check Dovy programs.
#[derive(Parser)]
#[command(name = "dovy", version, about, disable_help_subcommand = true)]
struct Cli {
    /// Run the MIR verifier (chapter 21.4) after every pass, as the
    /// compiler's own debug builds always do.
    #[arg(long, global = true)]
    verify_mir: bool,
    /// Use only the dependency cache and `vendor/`, never the network.
    #[arg(long, global = true)]
    offline: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create a project in a new directory.
    New { name: PathBuf },
    /// Build an executable from a project or a single `.dovy` file.
    Build(BuildArgs),
    /// Build and run. Arguments after `--` go to the program.
    Run {
        #[command(flatten)]
        build: BuildArgs,
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Check the program for errors without generating code.
    Check {
        /// A `.dovy` file, or a directory inside a project.
        path: Option<PathBuf>,
        /// Check again whenever a file changes, re-checking only the
        /// function bodies the change affects.
        #[arg(long)]
        watch: bool,
    },
    /// Format Dovy files in the one style (chapter 18.3).
    Fmt(fmt::FmtArgs),
    /// Run the project's tests (chapter 19).
    Test(test::TestArgs),
    /// Serve the Debug Adapter Protocol on standard input and output, for editors.
    Dap,
    /// Add a dependency: `dovy add github.com/acme/orm@0.9`.
    Add(deps::AddArgs),
    /// Remove a dependency.
    Remove { name: String },
    /// Move dependencies to the newest versions their requirements allow,
    /// and follow branches; only the named ones when given.
    Update { names: Vec<String> },
    /// Show newer versions of the dependencies.
    Outdated,
    /// Show the dependency graph.
    Tree,
    /// Show why a package is in the dependency graph.
    Why { name: String },
    /// Download every locked dependency into the cache.
    Fetch,
    /// Copy every dependency's source into `vendor/`.
    Vendor,
    /// Manage the dependency cache.
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
    /// Print the syntax tree of a file.
    #[command(hide = true)]
    Parse { file: PathBuf },
    /// Print the MIR of a program.
    #[command(hide = true)]
    Mir { path: Option<PathBuf> },
}

#[derive(Subcommand)]
enum CacheAction {
    /// Empty the cache of fetched packages.
    Clean,
}

#[derive(clap::Args)]
struct BuildArgs {
    /// A `.dovy` file, or a directory inside a project.
    path: Option<PathBuf>,
    /// An optimized build through LLVM.
    #[arg(long)]
    release: bool,
    /// The target to build for, such as `linux-arm64`; the default is this machine.
    #[arg(long)]
    target: Option<String>,
    /// Where to write the executable.
    #[arg(short, long)]
    output: Option<PathBuf>,
}

/// The stack of the thread that compiles. The parser bounds how deeply a
/// program nests (`dovy_syntax::MAX_NESTING` levels, chains of
/// `dovy_syntax::MAX_CHAIN` links), and the passes after it recurse along
/// the tree: this is room for the deepest program the parser accepts. It
/// is address space; only the pages a compilation touches are used.
const COMPILER_STACK: usize = 1 << 30;

/// The diagnostics shown in full; the count says how many there are.
const SHOWN_ERRORS: usize = 200;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let _ = OFFLINE.set(cli.offline);
    if cli.verify_mir {
        // SAFETY: nothing else runs yet; lowering reads the variable.
        unsafe { std::env::set_var("DOVY_VERIFY_MIR", "1") };
    }
    let compiler = std::thread::Builder::new().name("dovy".into()).stack_size(COMPILER_STACK);
    match compiler.spawn(move || command(cli)) {
        Ok(handle) => handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        Err(e) => {
            eprintln!("error: cannot start the compiler's thread: {e}");
            ExitCode::from(1)
        }
    }
}

fn command(cli: Cli) -> ExitCode {
    let result = match cli.command {
        Command::New { name } => project::create(&name).map_err(Failure::from).map(|()| {
            eprintln!("Created {}. Run it with: cd {} && dovy run", name.display(), name.display());
            ExitCode::SUCCESS
        }),
        Command::Build(args) => build(&args, false).map(|outputs| {
            for out in outputs {
                eprintln!("Built {}", out.display());
            }
            ExitCode::SUCCESS
        }),
        Command::Run { build: args, args: program_args } => {
            build(&args, true).and_then(|outputs| run(&outputs[0], &program_args))
        }
        Command::Check { path, watch: true } => watch(path.as_deref()),
        Command::Check { path, watch: false } => {
            frontend(path.as_deref(), &std::env::temp_dir()).map(|_| ExitCode::SUCCESS)
        }
        Command::Fmt(args) => fmt::run(&args),
        Command::Test(args) => test::run(&args, cli.offline),
        Command::Dap => dap::run().map(|()| ExitCode::SUCCESS).map_err(Failure::from),
        Command::Add(args) => done(deps::add(&args, cli.offline)),
        Command::Remove { name } => done(deps::remove(&name, cli.offline)),
        Command::Update { names } => done(deps::update(&names, cli.offline)),
        Command::Outdated => done(deps::outdated()),
        Command::Tree => done(deps::tree(cli.offline)),
        Command::Why { name } => done(deps::why(&name, cli.offline)),
        Command::Fetch => done(deps::fetch(cli.offline)),
        Command::Vendor => done(deps::vendor(cli.offline)),
        Command::Cache { action: CacheAction::Clean } => done(deps::cache_clean()),
        Command::Parse { file } => parse_tree(&file),
        Command::Mir { path } => frontend(path.as_deref(), &std::env::temp_dir()).map(|(_, program)| {
            print!("{program}");
            ExitCode::SUCCESS
        }),
    };
    match result {
        Ok(code) => code,
        Err(Failure::Reported) => ExitCode::from(1),
        Err(Failure::Message(m)) => {
            eprintln!("error: {m}");
            ExitCode::from(1)
        }
    }
}

/// `--offline`, for the commands that resolve dependencies.
static OFFLINE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

fn deps_options() -> project::DepOptions {
    project::DepOptions { offline: OFFLINE.get().copied().unwrap_or(false), ..Default::default() }
}

fn done(r: Result<(), String>) -> Result<ExitCode, Failure> {
    r.map(|()| ExitCode::SUCCESS).map_err(Failure::from)
}

enum Failure {
    /// Diagnostics were printed already.
    Reported,
    Message(String),
}

impl From<String> for Failure {
    fn from(m: String) -> Self {
        Failure::Message(m)
    }
}

/// Parse and lower: everything before code generation.
/// How the prelude's file is named in messages and debug information.
const PRELUDE_NAME: &str = "<prelude>";

fn frontend(path: Option<&Path>, single_out: &Path) -> Result<(project::Unit, dovy_mir::Program), Failure> {
    let unit = project::load(path, targets::host_triple(), single_out, &deps_options())?;
    let program = check_and_lower(&unit, None)?;
    Ok((unit, program))
}

/// Check `unit`, as the test view when `tests` is given, and lower it to
/// MIR, printing the diagnostics.
fn check_and_lower(
    unit: &project::Unit,
    tests: Option<&dovy_hir::testing::TestView>,
) -> Result<dovy_mir::Program, Failure> {
    // The prelude comes after the package's files (see `check_package`).
    let mut sources: Vec<diag::Source<'_>> =
        unit.files.iter().map(|f| diag::Source { path: &f.display, text: &f.text }).collect();
    sources.push(diag::Source { path: PRELUDE_NAME, text: dovy_hir::PRELUDE });
    let parses: Vec<_> = unit.files.iter().map(|f| dovy_syntax::parse(&f.text)).collect();

    let packages: Vec<&str> = unit.files.iter().map(|f| f.package.as_str()).collect();

    // Syntax errors come back with the type errors, in source order.
    let (hir, diags) = dovy_hir::check_view(&parses, &packages, &unit.file_scope, &unit.scopes, tests, unit.library);
    if diags.is_empty() {
        for d in hir.warnings.iter().filter(|d| !unit.files.get(d.file).is_some_and(|f| f.generated)) {
            eprint!(
                "{}",
                diag::render_warning(&diag::Diagnostic {
                    source: &sources[d.file],
                    range: d.range,
                    message: &d.message,
                    help: d.help.as_deref()
                })
            );
        }
        // Lowering asks for the position of every expression: each file's
        // line starts are found once, then searched.
        let lines: Vec<diag::Lines> = sources.iter().map(|s| diag::Lines::new(s.text)).collect();
        let locate = |span: dovy_hir::Span| {
            let (line, col) = lines[span.file].line_col(sources[span.file].text, span.range.start().into());
            dovy_mir::Loc { file: span.file as u32, line: line as u32, col: col as u32 }
        };
        let files = unit
            .files
            .iter()
            .map(|f| dovy_mir::SourceFile { display: f.display.clone(), path: f.path.display().to_string() })
            .chain([dovy_mir::SourceFile { display: PRELUDE_NAME.into(), path: PRELUDE_NAME.into() }])
            .collect();
        // Native targets are 64-bit; WebAssembly (4-byte pointers) arrives in Phase 4.
        let program = dovy_mir::lower::lower(&hir, &[unit.name.as_str()], 8, files, &locate);
        if std::env::var_os("DOVY_DUMP_MIR").is_some() {
            eprintln!("{program}");
        }
        return Ok(program);
    }
    let errors = diags.len();
    for d in diags.iter().take(SHOWN_ERRORS) {
        eprint!(
            "{}",
            diag::render(&diag::Diagnostic {
                source: &sources[d.file],
                range: d.range,
                message: &d.message,
                help: d.help.as_deref()
            })
        );
    }
    if errors > SHOWN_ERRORS {
        eprintln!("... and {} more", errors - SHOWN_ERRORS);
    }
    eprintln!("error: could not compile `{}`: {errors} error{}", unit.name, if errors == 1 { "" } else { "s" });
    Err(Failure::Reported)
}

/// `dovy check --watch`: check, then check again after each change, with
/// one incremental session (chapter 21.3), until interrupted.
fn watch(path: Option<&Path>) -> Result<ExitCode, Failure> {
    let mut session = dovy_hir::incremental::Session::new();
    let mut last: Option<Vec<String>> = None;
    loop {
        let unit = project::load(path, targets::host_triple(), &std::env::temp_dir(), &deps_options())?;
        let texts: Vec<String> = unit.files.iter().map(|f| f.text.clone()).collect();
        if last.as_ref() != Some(&texts) {
            let start = std::time::Instant::now();
            let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
            let packages: Vec<&str> = unit.files.iter().map(|f| f.package.as_str()).collect();
            session.set_packages(&packages);
            session.set_projects(&unit.file_scope, &unit.scopes);
            session.library = unit.library;
            let (_, diags) = session.check(&refs);
            let took = start.elapsed();
            let mut sources: Vec<diag::Source<'_>> =
                unit.files.iter().map(|f| diag::Source { path: &f.display, text: &f.text }).collect();
            sources.push(diag::Source { path: PRELUDE_NAME, text: dovy_hir::PRELUDE });
            for d in diags.iter().take(SHOWN_ERRORS) {
                eprint!(
                    "{}",
                    diag::render(&diag::Diagnostic {
                        source: &sources[d.file],
                        range: d.range,
                        message: &d.message,
                        help: d.help.as_deref()
                    })
                );
            }
            let st = session.stats();
            let verdict = match diags.len() {
                0 => "no errors".to_string(),
                1 => "1 error".to_string(),
                n => format!("{n} errors"),
            };
            let bodies = |n: usize| if n == 1 { "1 body".to_string() } else { format!("{n} bodies") };
            eprintln!(
                "[{}] {verdict}; {} checked, {} reused, in {:.1} ms",
                unit.name,
                bodies(st.checked),
                st.reused,
                took.as_secs_f64() * 1000.0
            );
            last = Some(texts);
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

/// Build the program, or the C library, and say what was written: the
/// executable, or the library's files.
fn build(args: &BuildArgs, for_run: bool) -> Result<Vec<PathBuf>, Failure> {
    if args.release {
        return Err("release builds go through the LLVM backend, which arrives in Phase 2 of the roadmap; dev builds (Cranelift) work now".to_string().into());
    }
    if let Some(name) = &args.target {
        let (triple, _) = targets::resolve(name)?;
        if triple != targets::host_triple() {
            return Err(format!(
                "this build of dovy only targets {}; cross-compilation to {name} arrives with the bundled linker and runtimes",
                targets::host_name()
            )
            .into());
        }
    }
    let single_out = if for_run {
        std::env::temp_dir().join("dovy-run")
    } else {
        std::env::current_dir().map_err(|e| e.to_string())?
    };
    let (unit, program) = frontend(args.path.as_deref(), &single_out)?;
    if unit.library {
        if for_run {
            return Err(format!(
                "`{}` is a C library, which has nothing to run; build it with `dovy build`, or test it with `dovy test`",
                unit.name
            )
            .into());
        }
        let (object, runtime) = emit_object(&unit, &program)?;
        let out = args.output.clone().unwrap_or(unit.out_dir.clone());
        return Ok(clib::build(&object, &runtime, &unit.name, &program, &unit.files, &out, &unit.c_libs.link)
            .map_err(|e| format!("{}{}", e.trim_end(), unit.c_libs.hints(None)))?);
    }
    let exe = args.output.clone().unwrap_or(unit.executable.clone());
    emit(&unit, &program, &exe)?;
    Ok(vec![exe])
}

/// Generate code for `program` and link it into `exe`.
fn emit(unit: &project::Unit, program: &dovy_mir::Program, exe: &Path) -> Result<(), Failure> {
    let (obj_path, runtime) = emit_object(unit, program)?;
    if let Some(dir) = exe.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    link::link(&obj_path, &runtime, exe, targets::host_triple(), &unit.c_libs.link)
        .map_err(|e| format!("{}{}", e.trim_end(), unit.c_libs.hints(None)))?;
    Ok(())
}

/// Generate code for `program` into the build directory, beside the
/// runtime library: the paths of the object and of the runtime.
fn emit_object(unit: &project::Unit, program: &dovy_mir::Program) -> Result<(PathBuf, PathBuf), Failure> {
    let isa = dovy_codegen_cranelift::target_isa(None).map_err(|e| e.to_string())?;
    let object = dovy_codegen_cranelift::compile(program, isa, &unit.name)
        .map_err(|e| format!("code generation failed: {e}"))?;

    std::fs::create_dir_all(&unit.out_dir).map_err(|e| format!("cannot create {}: {e}", unit.out_dir.display()))?;
    let windows = targets::host_triple().contains("windows");
    let obj_path = unit.out_dir.join(format!("{}.{}", unit.name, if windows { "obj" } else { "o" }));
    write(&obj_path, &object)?;
    let runtime = unit.out_dir.join(if windows { "dovy_runtime.lib" } else { "libdovy_runtime.a" });
    write_if_changed(&runtime, RUNTIME)?;
    Ok((obj_path, runtime))
}

/// The runtime library for this machine, built with the tool.
static RUNTIME: &[u8] = include_bytes!(env!("DOVY_RUNTIME_LIB"));

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    write(path, bytes)
}

fn run(exe: &Path, args: &[String]) -> Result<ExitCode, Failure> {
    let status = std::process::Command::new(exe)
        .args(args)
        .status()
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    Ok(match status.code() {
        Some(code) => ExitCode::from(code as u8),
        None => ExitCode::from(1),
    })
}

fn parse_tree(file: &Path) -> Result<ExitCode, Failure> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let parse = dovy_syntax::parse(&text);
    print!("{}", parse.debug_tree());
    Ok(if parse.errors().is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) })
}
