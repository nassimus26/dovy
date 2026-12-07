// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `dovy` command (chapter 18).

mod dap;
mod diag;
mod link;
mod project;
mod targets;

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
    },
    /// Serve the Debug Adapter Protocol on standard input and output, for editors.
    Dap,
    /// Print the syntax tree of a file.
    #[command(hide = true)]
    Parse { file: PathBuf },
    /// Print the MIR of a program.
    #[command(hide = true)]
    Mir { path: Option<PathBuf> },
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

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.verify_mir {
        // SAFETY: nothing else runs yet; lowering reads the variable.
        unsafe { std::env::set_var("DOVY_VERIFY_MIR", "1") };
    }
    let result = match cli.command {
        Command::New { name } => project::create(&name).map_err(Failure::from).map(|()| {
            eprintln!("Created {}. Run it with: cd {} && dovy run", name.display(), name.display());
            ExitCode::SUCCESS
        }),
        Command::Build(args) => build(&args, false).map(|exe| {
            eprintln!("Built {}", exe.display());
            ExitCode::SUCCESS
        }),
        Command::Run { build: args, args: program_args } => build(&args, true).and_then(|exe| run(&exe, &program_args)),
        Command::Check { path } => frontend(path.as_deref(), &std::env::temp_dir()).map(|_| ExitCode::SUCCESS),
        Command::Dap => dap::run().map(|()| ExitCode::SUCCESS).map_err(Failure::from),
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
    let unit = project::load(path, targets::host_triple(), single_out)?;
    // The prelude comes after the package's files (see `check_package`).
    let mut sources: Vec<diag::Source<'_>> =
        unit.files.iter().map(|f| diag::Source { path: &f.display, text: &f.text }).collect();
    sources.push(diag::Source { path: PRELUDE_NAME, text: dovy_hir::PRELUDE });
    let parses: Vec<_> = unit.files.iter().map(|f| dovy_syntax::parse(&f.text)).collect();

    // Syntax errors come back with the type errors, in source order.
    let (hir, diags) = dovy_hir::check_package(&parses);
    if diags.is_empty() {
        let locate = |span: dovy_hir::Span| {
            let (line, col) = diag::line_col(sources[span.file].text, span.range.start().into());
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
        return Ok((unit, program));
    }
    let errors = diags.len();
    for d in &diags {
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
    eprintln!("error: could not compile `{}`: {errors} error{}", unit.name, if errors == 1 { "" } else { "s" });
    Err(Failure::Reported)
}

fn build(args: &BuildArgs, for_run: bool) -> Result<PathBuf, Failure> {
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

    let isa = dovy_codegen_cranelift::target_isa(None).map_err(|e| e.to_string())?;
    let object = dovy_codegen_cranelift::compile(&program, isa, &unit.name)
        .map_err(|e| format!("code generation failed: {e}"))?;

    std::fs::create_dir_all(&unit.out_dir).map_err(|e| format!("cannot create {}: {e}", unit.out_dir.display()))?;
    let windows = targets::host_triple().contains("windows");
    let obj_path = unit.out_dir.join(format!("{}.{}", unit.name, if windows { "obj" } else { "o" }));
    write(&obj_path, &object)?;
    let runtime = unit.out_dir.join(if windows { "dovy_runtime.lib" } else { "libdovy_runtime.a" });
    write_if_changed(&runtime, RUNTIME)?;

    let exe = args.output.clone().unwrap_or(unit.executable);
    if let Some(dir) = exe.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    link::link(&obj_path, &runtime, &exe, targets::host_triple())?;
    Ok(exe)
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
