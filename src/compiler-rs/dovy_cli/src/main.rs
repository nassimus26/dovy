// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `dovy` command (chapter 18).

mod api;
mod apikey;
mod baseline;
mod bench;
mod board;
mod cachelock;
mod cadd;
mod cbom;
mod cbuild;
mod changed;
mod cimport;
mod clib;
mod compat;
mod config;
mod confine;
mod coverage;
mod cppbridge;
mod dap;
mod dap_profile;
mod db;
mod dbrunner;
mod deps;
mod diag;
mod doc;
mod docexamples;
mod emitted;
mod facts_json;
mod fingerprint;
mod fix;
mod fmt;
mod fused;
mod gobridge;
mod gpusources;
mod hot;
mod java;
mod jupyter;
mod jupyter_live;
mod kernels;
mod link;
mod lockfile;
mod lsp;
mod maven;
mod members;
mod migrate;
mod mirmutant;
mod mirtext;
mod openapi;
mod pgclient;
mod pgo;
mod probes;
mod project;
mod proto;
mod publish;
mod pystubs;
mod python;
mod replay;
mod rustbridge;
mod sbom;
mod script_fast;
mod script_worker;
mod scripts;
mod serve;
mod sign;
mod size;
mod stdlib;
mod svd;
mod targets;
mod task;
mod test;
mod testrun;
mod timings;
mod toolchain;
mod toolchains;
mod watchrun;
mod web;

use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Dovy: build, run and check Dovy programs.
/// A path that may be empty, as when `--record` names no file: the parser of
/// a path refuses that.
fn maybe_path() -> impl clap::builder::TypedValueParser<Value = PathBuf> {
    use clap::builder::{OsStringValueParser, TypedValueParser};
    OsStringValueParser::new().map(PathBuf::from)
}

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
    /// The dependency-injection profile to build for (chapter 24.4), over
    /// `[inject] profile` in dovy.toml.
    #[arg(long, global = true)]
    profile: Option<String>,
    /// Features to enable (chapter 12.7), with the project's defaults:
    /// `--features search,tracing`.
    #[arg(long, global = true, value_delimiter = ',')]
    features: Vec<String>,
    /// Leave out the features `default` lists in `[features]`.
    #[arg(long, global = true)]
    no_default_features: bool,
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
        /// Build and start the program again whenever a file of it
        /// changes (chapter 18.7).
        #[arg(long)]
        watch: bool,
        /// Record the run (chapter 33.4): what the program takes from
        /// outside goes to FILE, `<name>.dovytrace` when none is given,
        /// and `dovy replay FILE` runs the same build again on it.
        #[arg(long, value_name = "FILE", num_args = 0..=1, default_missing_value = "", value_parser = maybe_path())]
        record: Option<PathBuf>,
        /// Stop recording, not the program, when the recording reaches
        /// this size: bytes, or a number followed by K, M or G.
        #[arg(long, value_name = "SIZE", requires = "record")]
        record_limit: Option<String>,
        /// Encrypt the recording with the key in FILE, which is made with
        /// a new key when there is none. `dovy replay` takes the same.
        #[arg(long, value_name = "FILE", requires = "record")]
        record_key: Option<PathBuf>,
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Run a recorded run again (chapter 33.4): the same build, on the
    /// values the recording holds. It stops where the recording stops
    /// being exact, and says when the run is no longer the recorded one.
    Replay {
        /// The recording `dovy run --record` wrote.
        file: PathBuf,
        /// Stop at this operation of the recording, counted from 1, and
        /// say which it is and where the program is. A debugger stops
        /// there with a breakpoint on `dovy_replay_reached`.
        #[arg(long, value_name = "N")]
        until: Option<u64>,
        /// The `@Hidden` settings of the recorded run, of which the
        /// recording holds only digests: a line `NAME=value` for each, or
        /// `NAME=@PATH` for the content of a file.
        #[arg(long, value_name = "FILE")]
        secrets: Option<PathBuf>,
        /// The key of an encrypted recording, as `dovy run --record` was
        /// given it.
        #[arg(long, value_name = "FILE")]
        record_key: Option<PathBuf>,
        #[command(flatten)]
        build: BuildArgs,
    },
    /// Run a task declared under `[tasks]` in `dovy.toml`, a `dovy`
    /// command by name; without a name, list the tasks.
    Task {
        /// The task's name.
        name: Option<String>,
        /// Words added after the task's own.
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Check the program for errors without generating code.
    Check {
        /// A `.dovy` file, or a directory inside a project.
        path: Option<PathBuf>,
        /// Check the members of these groups of the workspace (chapter
        /// 12.6): names separated by commas, or `all`.
        #[arg(long, value_name = "GROUP[,GROUP]")]
        group: Option<String>,
        /// Check one member of the workspace, by its directory or name.
        #[arg(short = 'p', long = "package", value_name = "MEMBER")]
        package: Option<String>,
        /// How many members of a workspace are worked on at once; the
        /// default is one for each processor.
        #[arg(short = 'j', long, value_name = "N")]
        jobs: Option<usize>,
        /// The member this `dovy` was started for by the `dovy` working on
        /// the workspace.
        #[arg(long, hide = true, value_name = "DIR")]
        member: Option<PathBuf>,
        /// Check again whenever a file changes, re-checking only the
        /// function bodies the change affects.
        #[arg(long)]
        watch: bool,
        /// Print what the functions of this name may do and through which
        /// call: park, take other objects' locks (chapter 18.2). With no
        /// name, a line for each function that has a mark or takes a
        /// function (chapter 34.6).
        #[arg(long, value_name = "NAME", num_args = 0..=1, default_missing_value = "")]
        effects: Option<String>,
        /// Print what each line of the functions of this name costs: the
        /// copies of buffers, allocations, boxes, dynamic calls, locks and
        /// parks, with when and why (chapter 33.1).
        #[arg(long, value_name = "NAME")]
        costs: Option<String>,
        /// With `--costs`, the functions it calls as well.
        #[arg(long, requires = "costs")]
        deep: bool,
        /// Print each place where a value must meet the condition of a
        /// type, whether it is proved or checked, and why (chapter 32.12):
        /// in the functions of this name, or in all of them. With `--json`,
        /// for tools.
        #[arg(long, value_name = "NAME", num_args = 0..=1, default_missing_value = "")]
        facts: Option<String>,
        /// With `--costs`, the reference counts and the copies of large
        /// values this compiler leaves.
        #[arg(long, requires = "costs")]
        counts: bool,
        /// Print the names of Python modules the program uses through `dyn`,
        /// and where their types would come from (chapter 15.3).
        #[arg(long)]
        python_types: bool,
        /// Compare the public API with an earlier version, given by its tag
        /// or its number, and say of each difference whether it breaks who
        /// uses the package (chapter 33.5).
        #[arg(long, value_name = "TAG", conflicts_with_all = ["group", "package", "watch", "json", "effects", "costs"])]
        compatibility: Option<String>,
        /// What `--compatibility` compares of the bodies.
        #[arg(long, hide = true)]
        summaries: bool,
        /// Print every problem as JSON, with its fixes and their class
        /// (`proven` or `compiles`) and the problem it shares a cause with.
        /// With `--facts`, print its conditions as JSON instead.
        #[arg(long)]
        json: bool,
    },
    /// Apply the compiler's proven fixes (chapter 18.2), and list the
    /// fixes that need a choice.
    Fix(fix::FixArgs),
    /// Format Dovy files in the one style (chapter 18.3).
    Fmt(fmt::FmtArgs),
    /// Run the project's tests (chapter 19).
    Test(test::TestArgs),
    /// Run the project's `bench` blocks in a release build, one at a time,
    /// and report each `measure` (chapter 19.11, 19.14).
    Bench(test::BenchArgs),
    /// Write documentation; `--openapi` writes the OpenAPI document of the
    /// project's controllers (chapter 24.5).
    Doc(doc::DocArgs),
    /// Serve the Debug Adapter Protocol on standard input and output, for editors.
    Dap,
    /// Serve the Language Server Protocol on standard input and output, for editors.
    Lsp {
        /// Accepted for clients that name the transport (`vscode-languageclient`
        /// adds it); standard input and output are the only one.
        #[arg(long)]
        stdio: bool,
        /// Serve nothing: print the file where a source of the library is
        /// shown, `<prelude>` or `<std>/json/json.dovy`, as in a stack trace.
        #[arg(long, value_name = "NAME", conflicts_with = "stdio")]
        source: Option<String>,
    },
    /// Add a dependency: `dovy add github.com/acme/orm@0.9`, or a package
    /// of the registry: `dovy add json@1.2`.
    Add(deps::AddArgs),
    /// Search the registry for packages by name, keyword or description.
    Search {
        words: Vec<String>,
        /// A registry other than the default one.
        #[arg(long)]
        registry: Option<String>,
    },
    /// Set a new version in dovy.toml, commit it and tag it, refusing one
    /// that is not newer than the last release.
    Release(publish::ReleaseArgs),
    /// Write the registry entry of the version in dovy.toml, from its
    /// pushed tag, and give the link that proposes it to the registry.
    Publish(publish::PublishArgs),
    /// Remove a dependency; with `--go`, a Go module of `[go-dependencies]`;
    /// with `--rust`, a crate of `[rust-dependencies]`.
    Remove {
        name: String,
        #[arg(long)]
        go: bool,
        #[arg(long, conflicts_with = "go")]
        rust: bool,
        /// A package of `[python-dependencies]`.
        #[arg(long, conflicts_with_all = ["go", "rust"])]
        python: bool,
        /// A library of `[c-dependencies]`.
        #[arg(long, conflicts_with_all = ["go", "rust", "python"])]
        c: bool,
    },
    /// Run the project's Python in its own environment: a prompt, a script
    /// or a module, as `dovy python -m pip list` (chapter 15.3).
    Python {
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Move dependencies to the newest versions their requirements allow,
    /// and follow branches; only the named ones when given.
    Update { names: Vec<String> },
    /// Show newer versions of the dependencies.
    Outdated,
    /// Show the dependency graph.
    Tree {
        /// Every package of the graph but the root as JSON, one object
        /// each with its `name`, `version` and source directory `root`, for
        /// editors that show dependencies as libraries.
        #[arg(long)]
        json: bool,
        /// Each Python package, the library of Dovy's own that replaces it,
        /// and the names the program takes from each (chapter 15.10).
        #[arg(long, conflicts_with = "json")]
        native: bool,
    },
    /// Show why a package is in the dependency graph.
    Why { name: String },
    /// Download every locked dependency into the cache, and lock and
    /// install the foreign packages of each `--target` (12.11).
    Fetch {
        /// A target to lock and install Python packages for; the machine's
        /// own when none is given. May be repeated.
        #[arg(long)]
        target: Vec<String>,
    },
    /// Copy every dependency's source into `vendor/`.
    Vendor,
    /// Sign a build's output, its bill of materials and its provenance
    /// together, with ML-DSA-65 and Ed25519, into `<output>.sig`
    /// (chapter 18.12). `--new-key <file>` makes a key pair instead.
    Sign {
        /// The built executable or library.
        output: Option<PathBuf>,
        /// The private key, made by `dovy sign --new-key`.
        #[arg(long)]
        key: Option<PathBuf>,
        /// A command that signs: it reads the text to sign on its standard
        /// input and prints `ml-dsa-65 <base64>` and `ed25519 <base64>`.
        #[arg(long, conflicts_with = "key")]
        key_command: Option<String>,
        /// Write a new private key to this file and its public key beside
        /// it, `<file>.pub`.
        #[arg(long, conflicts_with_all = ["key", "key_command", "output"])]
        new_key: Option<PathBuf>,
    },
    /// Check the signature of a build's output, its bill of materials and
    /// its provenance (chapter 18.12).
    Verify {
        output: PathBuf,
        /// The public key (`<file>.pub`), or the private key.
        #[arg(long)]
        key: PathBuf,
    },
    /// Print the bill of materials of a built program (chapter 18.12).
    Sbom { binary: PathBuf },
    /// Show the targets this `dovy` builds for, and what each still needs
    /// (chapter 23.4).
    Targets,
    /// The releases of Dovy: list them, download one into
    /// ~/.dovy/toolchains (shared with the editor plugins), or make one the
    /// `dovy` on the PATH (chapter 18.5).
    Toolchain {
        #[command(subcommand)]
        action: toolchains::Action,
    },
    /// See what a build lets other nodes call, and compare two builds
    /// before a rolling upgrade (chapter 29.8).
    Cluster {
        #[command(subcommand)]
        action: ClusterAction,
    },
    /// The Jupyter kernel: `dovy jupyter install` registers it (chapter 18.7).
    Jupyter {
        #[command(subcommand)]
        action: jupyter::JupyterAction,
    },
    /// Describe the program's configuration settings (chapter 24.3).
    Config {
        #[command(subcommand)]
        action: config::ConfigAction,
    },
    /// List the Dovy programs that run on this machine, or show what one
    /// does: its processor time, memory, fibers and waits (chapter 20.10).
    #[command(disable_help_flag = true)]
    Monitor {
        /// The arguments of `dovy-monitor monitor`: `[PID [--once |
        /// --stacks | --web [--port N]]]`.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Record where a program spends its time, one that runs or one it
    /// starts, and read such recordings (chapter 20.9).
    #[command(disable_help_flag = true)]
    Profile {
        /// The arguments of `dovy-monitor profile`: `cpu PID [--for 30s]
        /// [--hz N] [-o FILE]`, the same for `wall`, `locks` and `memory`,
        /// `cpu -- PROGRAM [ARGUMENTS]` to start a program and record all
        /// of it, `show FILE`, `diff BEFORE AFTER` or `export FILE
        /// --format html|folded|pprof|json`.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Serve a folder of `.dovy` pages next to HTML and CSS, as shared
    /// hosting serves PHP, over HTTP, FastCGI or CGI (chapter 31.11).
    #[command(disable_help_flag = true)]
    Serve {
        /// The arguments of `dovy-serve`: `[DIR] [--listen HOST:PORT |
        /// --fastcgi HOST:PORT | --cgi | --check] [--sites DIR] ...`.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Manage database migrations and see repositories' SQL (chapter 24.6).
    Db {
        #[command(subcommand)]
        action: db::DbAction,
    },
    /// Migrate code from another language (chapter 16).
    #[command(args_conflicts_with_subcommands = true)]
    Migrate {
        #[command(subcommand)]
        action: Option<migrate::MigrateAction>,
        #[command(flatten)]
        args: migrate::MigrateArgs,
    },
    /// Manage the dependency cache.
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
    /// Print the syntax tree of a file.
    #[command(hide = true)]
    Parse { file: PathBuf },
    /// Print what the first pass of checking collects from a file.
    #[command(hide = true)]
    Declarations { file: PathBuf },
    /// Print the functions the first pass of checking collects from a file.
    #[command(hide = true)]
    Signatures { file: PathBuf },
    /// Print the members the first pass of checking writes for the types
    /// of a file.
    #[command(hide = true)]
    Generated { file: PathBuf },
    /// Print a file as the compiler sees it once its annotations ran: the
    /// members they generated, as `extend` blocks marked with the
    /// annotation (13.9).
    Expand { file: PathBuf },
    /// Explain what the compiler does to a file's code: `wrappers` lists
    /// every wrapped function with the annotations around it, outermost
    /// first (13.6), `security` every route of its program with who may call
    /// it (24.12), and `annotations` those of the program that stand for a
    /// standard one, the switches of the configuration and the methods left
    /// out of an annotation of their type (13.6). Without a file, the
    /// project of the current directory.
    Explain { what: String, file: Option<PathBuf> },
    /// List what the program trusts without a check: each named fact, the
    /// package that answers for it and the functions that give it (13.6).
    /// Without a path, the project of the current directory.
    Audit { path: Option<PathBuf> },
    /// Work on what the `security` package needs (24.12).
    Security {
        #[command(subcommand)]
        action: apikey::SecurityAction,
    },
    /// Write the bindings of a C++ header (chapter 15.6) or a Rust crate
    /// (chapter 15.4) to disk: the Dovy package `import cpp` or `import
    /// rust` would make, and the C++ shims it calls, to read them or to
    /// start a curated wrapper from. For `svd`, the registers of a chip,
    /// from its vendor's file (chapter 23.8).
    Bind {
        /// The language of the library, `cpp` or `rust`, or `svd`.
        lang: String,
        /// The header, the crate of the project (`regex`, `regex::bytes`), or
        /// the SVD file.
        header: PathBuf,
        /// The package's name (the header's stem or the module's name by
        /// default).
        #[arg(long = "as")]
        name: Option<String>,
        /// The directory to write to (`bindings/<name>` by default).
        #[arg(short = 'o', long = "out")]
        out: Option<PathBuf>,
        /// A directory to search for the headers it includes.
        #[arg(short = 'I')]
        include: Vec<PathBuf>,
    },
    /// Print a file with the classes and derivatives the compiler writes
    /// into it before checking.
    #[command(hide = true)]
    Expanded { file: PathBuf },
    /// Print the bodies the checker makes for the functions of a file.
    #[command(hide = true)]
    Bodies { file: PathBuf },
    /// Print the bodies of a file after compile-time evaluation.
    #[command(hide = true)]
    Evaluated { file: PathBuf },
    /// Write the files of a project with its dependencies into `out`, with
    /// the package and project of each (`layout.txt`) and what the first
    /// pass collects from them (`signatures.txt`), for the compiler
    /// written in Dovy to compare.
    #[command(hide = true)]
    Unit {
        path: PathBuf,
        out: PathBuf,
        /// The unit as a build takes it: without the project's tests and
        /// its dev-dependencies.
        #[arg(long)]
        build: bool,
    },
    /// Print the problems the first pass records in a file.
    #[command(hide = true)]
    Problems { file: PathBuf },
    /// Print the warnings a check of a file gives.
    #[command(hide = true)]
    Warnings { file: PathBuf },
    /// Print the MIR of a program.
    #[command(hide = true)]
    Mir { path: Option<PathBuf> },
    /// Print the MIR of a program whole, in the form the compiler written
    /// in Dovy reads (`src/compiler/src/mir`).
    #[command(hide = true)]
    MirText {
        path: Option<PathBuf>,
        /// Record line coverage in the files of these numbers, as `dovy
        /// test --coverage` does in the files it measures.
        #[arg(long, value_delimiter = ',')]
        cover: Vec<u32>,
        /// The program as `dovy test` lowers it, without the runner it
        /// generates: its test code with it, each `test` block a function.
        #[arg(long)]
        tests: bool,
    },
    /// Print the MIR verifier's report on a program, or with `--mutant` on
    /// one function of it broken by the seed, the broken program written
    /// to `--out`.
    #[command(hide = true)]
    MirVerify {
        path: Option<PathBuf>,
        #[arg(long)]
        mutant: Option<u64>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Print the LLVM IR the release backend writes for a program, after a
    /// first line giving the dot-product features it asked clang for, so
    /// that the compiler written in Dovy (`src/compiler/src/codegen`) can be
    /// given the same.
    /// `--target` names the triple to write it for (the host's when left
    /// out), so that each platform's C convention can be checked anywhere.
    #[command(hide = true)]
    LlvmIr {
        path: Option<PathBuf>,
        #[arg(long)]
        target: Option<String>,
        /// Split the program as a release build split across cores does,
        /// into this many parts, and print each part's IR after a line
        /// `; part I`.
        #[arg(long)]
        parts: Option<usize>,
        /// Run clang on the IR as a release build does (with `--release`)
        /// or a dev one, and write the object, trace table included, to
        /// this file; with `--parts`, part I goes to `FILE.I`.
        #[arg(long)]
        object: Option<PathBuf>,
        #[arg(long)]
        release: bool,
        /// With `--object`, print and build instead the half of a mixed dev
        /// build that LLVM compiles: the `@Optimize` functions, as part 1
        /// of 2.
        #[arg(long)]
        mixed: bool,
        /// With `--object`, write what the optimizer did to this file, as
        /// `dovy build --explain` does.
        #[arg(long)]
        explain: Option<PathBuf>,
        /// Print instead the sample profile `dovy build --pgo` makes of this
        /// recording, and after a line `; IR` the IR of such a build.
        #[arg(long)]
        pgo: Vec<String>,
    },
    /// Run the benchmark gates of chapter 27.9 from `bench/manifest.toml`.
    #[command(hide = true)]
    BenchGate(bench::GateArgs),
    /// Run a program in the reference MIR interpreter (chapter 21.8),
    /// which checks every memory access. Arguments after `--` go to the
    /// program.
    /// The full engine of the `script` package (chapter 31.10): checks
    /// and runs the scripts of the program that started it.
    #[command(hide = true)]
    ScriptWorker {
        /// A folder checked scripts are kept in between runs.
        #[arg(long)]
        cache: Option<PathBuf>,
    },
    #[command(hide = true)]
    Interpret {
        path: Option<PathBuf>,
        #[arg(last = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand)]
enum CacheAction {
    /// Empty the cache of fetched packages.
    Clean,
}

#[derive(clap::Args, Clone)]
struct BuildArgs {
    /// A `.dovy` file, or a directory inside a project.
    path: Option<PathBuf>,
    /// An optimized build through LLVM.
    #[arg(long)]
    release: bool,
    /// The target to build for, such as `linux-arm64`; the default is this machine.
    #[arg(long)]
    target: Option<String>,
    /// The microcontroller to link for, such as `stm32f405`, with a target
    /// that has no operating system (chapter 23.8).
    #[arg(long)]
    chip: Option<String>,
    /// Where to write the executable.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// The instruction-set baseline of release code (chapter 23.4):
    /// `native` for this machine, a level such as `x86-64-v3` or `armv9`,
    /// or a processor such as `znver4` or `apple-m1`.
    #[arg(long)]
    cpu: Option<String>,
    /// Write what the optimizer did, by source line, beside the build
    /// (`<name>.explain.txt`): inlining, vectorization and unrolling, and
    /// why they did not happen (chapter 27.3).
    #[arg(long)]
    explain: bool,
    /// Profile-guided optimization, for release builds (chapter 27.3):
    /// `record` builds a program that writes its profile each time it runs;
    /// a path (the recorded directory, a `.profraw` or a `.profdata`)
    /// optimizes with that profile. So does a `.dovyrec` that `dovy profile
    /// cpu` made of any running build, or a directory of them (20.9): the
    /// option may be repeated to merge several. `auto` runs the project's
    /// `bench` blocks and optimizes for what they did.
    #[arg(long, value_name = "record|auto|PATH")]
    pgo: Vec<String>,
    /// For `wasm32-web`: put the first frame of a Dovy-UI program in its
    /// page, as an image and static HTML, for search engines and until the
    /// program is loaded (chapter 30.7). The program is built for this
    /// machine too and run once for it. The size is the window's.
    #[arg(long, value_name = "WIDTHxHEIGHT", num_args = 0..=1, require_equals = true, default_missing_value = "1280x800")]
    prerender: Option<String>,
    /// List what the binary contains, by package, by runtime component and
    /// by function, with what made each one reachable (chapter 23.7).
    #[arg(long)]
    size_report: bool,
    /// Say how long each phase of the build took: loading, checking,
    /// lowering to MIR, code generation and linking.
    #[arg(long)]
    timings: bool,
    /// The bill of materials written beside the output,
    /// `<output>.sbom.json` (chapter 18.12): `cyclonedx`, the default of
    /// release builds, `spdx`, or `none`. Dev builds write one when asked.
    #[arg(long, value_name = "cyclonedx|spdx|none", num_args = 0..=1, default_missing_value = "cyclonedx")]
    sbom: Option<String>,
    /// Write `<output>.provenance.json`, an in-toto statement of SLSA
    /// provenance: the hashes of the output, the sources and the lock
    /// file, the compiler and the command (chapter 18.12).
    #[arg(long)]
    provenance: bool,
    /// Write `<output>.cluster-manifest`, the remote methods and tasks of
    /// the build and the shapes of the values they send, for
    /// `dovy cluster check` and deployment tools (chapter 29.8).
    #[arg(long)]
    cluster_manifest: bool,
    /// In a workspace, the members of these groups (`drivers`,
    /// `drivers,kafka`, or `all`), chapter 12.6.
    #[arg(long, value_name = "GROUP[,GROUP]")]
    group: Option<String>,
    /// In a workspace, this one member, by its directory, path or name.
    #[arg(short = 'p', long = "package", value_name = "MEMBER")]
    package: Option<String>,
    /// How many members of a workspace are worked on at once; the
    /// default is one for each processor.
    #[arg(short = 'j', long, value_name = "N")]
    jobs: Option<usize>,
    /// The member this `dovy` was started for by the `dovy` working on
    /// the workspace.
    #[arg(long, hide = true, value_name = "DIR")]
    member: Option<PathBuf>,
}

/// What code generation does beyond the build mode.
#[derive(Default)]
pub(crate) struct Extra {
    /// Where to write the `--explain` report.
    explain: Option<PathBuf>,
    profile: dovy_codegen::Profile,
    cpu: Option<String>,
}

/// The stack of the thread that compiles. The parser bounds how deeply a
/// program nests (`dovy_syntax::MAX_NESTING` levels, chains of
/// `dovy_syntax::MAX_CHAIN` links), and the passes after it recurse along
/// the tree: this is room for the deepest program the parser accepts. It
/// is address space; only the pages a compilation touches are used.
const COMPILER_STACK: usize = 1 << 30;

/// The diagnostics shown in full; the count says how many there are.
const SHOWN_ERRORS: usize = 200;

/// The words of a file run as a script (18.1). `#!/usr/bin/env dovy`
/// starts `dovy ./hi.dovy Dana`: a `.dovy` file first is run. With a `#!`
/// line, the words after the file are the program's, as `--` would make
/// them, unless the first starts with `-`: `#!/usr/bin/env -S dovy run`
/// starts `dovy run ./hi.dovy Dana`.
fn script_argv(mut argv: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    let is_file = |a: &std::ffi::OsString| {
        let p = std::path::Path::new(a);
        p.extension().is_some_and(|e| e == "dovy") && p.is_file()
    };
    if argv.len() > 1 && is_file(&argv[1]) {
        argv.insert(1, "run".into());
    }
    // A first word starting with `-` is still `dovy`'s (`--release`).
    let first_is_option = argv.get(3).is_some_and(|a| a.to_string_lossy().starts_with('-'));
    if argv.len() > 3
        && argv[1] == "run"
        && is_file(&argv[2])
        && !first_is_option
        && !argv[3..].iter().any(|a| a == "--")
    {
        let mut first = [0u8; 2];
        let shebang = std::fs::File::open(&argv[2])
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut first))
            .is_ok_and(|()| &first == b"#!");
        if shebang {
            argv.insert(3, "--".into());
        }
    }
    argv
}

/// Everything runs on a thread of the compiler's stack size, the reading of
/// the command line included: Windows gives a main thread 1 MiB, which clap
/// alone overflows in an unoptimized build with this many commands.
fn main() -> ExitCode {
    let compiler = std::thread::Builder::new().name("dovy".into()).stack_size(COMPILER_STACK);
    match compiler.spawn(start) {
        Ok(handle) => handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
        Err(e) => {
            eprintln!("error: cannot start the compiler's thread: {e}");
            ExitCode::from(1)
        }
    }
}

fn start() -> ExitCode {
    let cli = Cli::parse_from(script_argv(std::env::args_os().collect()));
    let _ = OFFLINE.set(cli.offline);
    dovy_hir::inject::set_profile(cli.profile.clone());
    // `dovy run` and `dovy test` run in `dev` unless a profile is chosen
    // (24.3).
    if matches!(
        cli.command,
        Command::Run { .. }
            | Command::Replay { .. }
            | Command::Test(..)
            | Command::Explain { .. }
            | Command::Audit { .. }
    ) {
        dovy_hir::inject::set_command_profile(Some("dev".into()));
    }
    if matches!(cli.command, Command::Run { .. } | Command::Replay { .. } | Command::Test(..)) {
        // The full script engine of the program it starts is this `dovy`,
        // not another version that comes first on the `PATH`.
        if std::env::var_os("DOVY_SCRIPT_WORKER").is_none()
            && let Ok(this) = std::env::current_exe()
        {
            // SAFETY: nothing else runs yet.
            unsafe { std::env::set_var("DOVY_SCRIPT_WORKER", this) };
        }
    }
    dovy_hir::facts::ask(cli.features.clone(), cli.no_default_features);
    if cli.verify_mir {
        // SAFETY: nothing else runs yet; lowering reads the variable.
        unsafe { std::env::set_var("DOVY_VERIFY_MIR", "1") };
    }
    command(cli)
}

fn command(cli: Cli) -> ExitCode {
    let result = match cli.command {
        Command::New { name } => project::create(&name).map_err(Failure::from).map(|()| {
            eprintln!("Created {}. Run it with: cd {} && dovy run", name.display(), name.display());
            ExitCode::SUCCESS
        }),
        Command::Build(args) => build_selected(&args).map(|outputs| {
            for out in outputs {
                eprintln!("Built {}", out.display());
            }
            ExitCode::SUCCESS
        }),
        Command::Run { watch: true, record: Some(_), .. } => {
            Err("`--record` records one run: it does not go with `--watch`".to_string().into())
        }
        Command::Run { build: args, watch: true, args: program_args, .. } => watchrun::run(&args, &program_args),
        Command::Run { build: args, args: program_args, record: Some(file), record_limit, record_key, .. } => {
            KEEPS_SCRIPTS.store(true, std::sync::atomic::Ordering::Relaxed);
            let code = replay::record(args, &file, record_limit.as_deref(), record_key.as_deref(), &program_args);
            let _ = std::fs::remove_dir_all(run_dir());
            code
        }
        Command::Run { build: args, args: program_args, .. } => {
            KEEPS_SCRIPTS.store(true, std::sync::atomic::Ordering::Relaxed);
            let code = build(&args, true).and_then(|outputs| run(&outputs[0], &program_args));
            let _ = std::fs::remove_dir_all(run_dir());
            code
        }
        Command::Replay { file, until, secrets, record_key, build: args } => {
            KEEPS_SCRIPTS.store(true, std::sync::atomic::Ordering::Relaxed);
            let code = replay::replay(&file, args, until, record_key.as_deref(), secrets.as_deref());
            let _ = std::fs::remove_dir_all(run_dir());
            code
        }
        Command::Task { name, args } => task::run(name.as_deref(), &args).map_err(Failure::Message),
        Command::Check { path, compatibility: Some(tag), .. } => done(compat::check(path.as_deref(), &tag)),
        Command::Check { path, summaries: true, .. } => summaries(path.as_deref()),
        Command::Check {
            path,
            group,
            package,
            jobs,
            member,
            watch,
            effects,
            costs,
            deep,
            facts,
            counts,
            python_types,
            json,
            ..
        } => {
            let chosen = (group.as_deref(), package.as_deref(), jobs, member.as_deref());
            check(
                path.as_deref(),
                chosen,
                watch,
                effects.as_deref(),
                costs.as_deref().map(|c| (c, deep, counts)),
                facts.as_deref(),
                python_types,
                json,
            )
        }
        Command::Fix(args) => fix::run(&args),
        Command::Fmt(args) => fmt::run(&args),
        Command::Test(args) => test::run(&args, cli.offline),
        Command::Bench(args) => test::bench(&args, cli.offline),
        Command::Doc(args) => doc::run(&args, cli.offline),
        Command::Dap => dap::run().map(|()| ExitCode::SUCCESS).map_err(Failure::from),
        Command::Lsp { source: Some(name), .. } => match lsp::source(&name) {
            Ok(path) => {
                println!("{}", path.display());
                Ok(ExitCode::SUCCESS)
            }
            Err(e) => Err(Failure::from(e)),
        },
        Command::Lsp { .. } => {
            lsp::run().map(|clean| if clean { ExitCode::SUCCESS } else { ExitCode::from(1) }).map_err(Failure::from)
        }
        Command::Add(args) => done(deps::add(&args, cli.offline)),
        Command::Search { words, registry } => done(publish::search(&words, registry.as_deref(), cli.offline)),
        Command::Release(args) => done(publish::release(&args)),
        Command::Publish(args) => done(publish::publish(&args, cli.offline)),
        Command::Python { args } => match deps::python(&args, cli.offline) {
            Ok(status) => Ok(ExitCode::from(status.clamp(0, 255) as u8)),
            Err(e) => done(Err(e)),
        },
        Command::Remove { name, go, rust, python, c } => done(if c {
            deps::remove_c(&name)
        } else if python {
            deps::remove_python(&name, cli.offline)
        } else if go {
            deps::remove_go(&name)
        } else if rust {
            deps::remove_rust(&name)
        } else {
            deps::remove(&name, cli.offline)
        }),
        Command::Update { names } => done(deps::update(&names, cli.offline)),
        Command::Outdated => done(deps::outdated()),
        Command::Tree { native: true, .. } => done(deps::tree_native(cli.offline)),
        Command::Tree { json, .. } => done(deps::tree(json, cli.offline)),
        Command::Why { name } => done(deps::why(&name, cli.offline)),
        Command::Fetch { target } => done(deps::fetch(&target, cli.offline)),
        Command::Vendor => done(deps::vendor(cli.offline)),
        Command::Cache { action: CacheAction::Clean } => done(deps::cache_clean()),
        Command::Cluster { action } => cluster(&action),
        Command::Db { action } => done(db::run(&action)),
        Command::Monitor { args } => serve::monitor("monitor", &args).map_err(Failure::from),
        Command::Profile { args } => serve::monitor("profile", &args).map_err(Failure::from),
        Command::Serve { args } => serve::run(&args).map_err(Failure::from),
        Command::Config { action } => done(config::run(&action)),
        Command::Jupyter { action } => jupyter::run(&action),
        Command::Migrate { action: Some(action), .. } => done(migrate::run(&action)),
        Command::Migrate { action: None, args } => done(migrate::migrate(&args)),
        Command::Sign { output, key, key_command, new_key } => {
            let result = match (new_key, output) {
                (Some(path), _) => sign::new_key(&path),
                (None, Some(output)) => sign::sign(&output, key.as_deref(), key_command.as_deref()),
                (None, None) => Err("`dovy sign` takes the output to sign, or `--new-key <file>`".to_string()),
            };
            result
                .map(|m| {
                    eprintln!("{m}");
                    ExitCode::SUCCESS
                })
                .map_err(Failure::from)
        }
        Command::Verify { output, key } => sign::verify(&output, &key)
            .map(|m| {
                eprintln!("{m}");
                ExitCode::SUCCESS
            })
            .map_err(Failure::from),
        Command::Sbom { binary } => sbom::show(&binary)
            .map(|text| {
                print!("{text}");
                ExitCode::SUCCESS
            })
            .map_err(Failure::from),
        Command::Toolchain { action } => done(toolchains::run(&action, cli.offline)),
        Command::Targets => {
            print!("{}", toolchain::report());
            Ok(ExitCode::SUCCESS)
        }
        Command::Parse { file } => parse_tree(&file),
        Command::Declarations { file } => {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()));
            text.map(|text| {
                print!("{}", dovy_hir::declarations(&[dovy_syntax::parse(&text)]));
                ExitCode::SUCCESS
            })
            .map_err(Failure::from)
        }
        Command::Signatures { file } => {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()));
            text.map(|text| {
                print!("{}", dovy_hir::signatures(&[dovy_syntax::parse(&text)]));
                ExitCode::SUCCESS
            })
            .map_err(Failure::from)
        }
        Command::Expand { file } => expand(&file),
        Command::Explain { what, file } => explain(&what, file.as_deref()),
        Command::Audit { path } => audit(path.as_deref()),
        Command::Security { action } => apikey::run(action),
        Command::Bind { lang, header, name, out, include } => {
            if lang == "rust" {
                rustbridge::bind(&header.to_string_lossy(), name.as_deref(), out.as_deref())
                    .map_err(Failure::Message)
                    .map(|done| {
                        println!("{done}");
                        ExitCode::SUCCESS
                    })
            } else if lang == "svd" {
                svd::bind(&header, name.as_deref(), out.as_deref()).map_err(Failure::Message).map(|done| {
                    println!("{done}");
                    ExitCode::SUCCESS
                })
            } else if lang != "cpp" {
                Err(Failure::Message(format!(
                    "`dovy bind {lang}` is not a command: `dovy bind cpp HEADER`, `dovy bind rust CRATE` and `dovy bind svd FILE` are"
                )))
            } else {
                cppbridge::bind(&header, name.as_deref(), out.as_deref(), &include).map_err(Failure::Message).map(
                    |done| {
                        println!("{done}");
                        ExitCode::SUCCESS
                    },
                )
            }
        }
        Command::Expanded { file } => {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()));
            text.map(|text| {
                print!("{}", dovy_hir::expanded(&[dovy_syntax::parse(&text)]));
                ExitCode::SUCCESS
            })
            .map_err(Failure::from)
        }
        Command::Bodies { file } => {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()));
            text.map(|text| {
                print!("{}", dovy_hir::bodies(&[dovy_syntax::parse(&text)]));
                ExitCode::SUCCESS
            })
            .map_err(Failure::from)
        }
        Command::Evaluated { file } => {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()));
            text.map(|text| {
                print!("{}", dovy_hir::evaluated(&[dovy_syntax::parse(&text)]));
                ExitCode::SUCCESS
            })
            .map_err(Failure::from)
        }
        Command::Unit { path, out, build } => {
            write_unit(&path, &out, build).map(|()| ExitCode::SUCCESS).map_err(Failure::from)
        }
        Command::Warnings { file } => {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()));
            text.map(|text| {
                print!("{}", dovy_hir::warnings(&[dovy_syntax::parse(&text)]));
                ExitCode::SUCCESS
            })
            .map_err(Failure::from)
        }
        Command::Problems { file } => {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()));
            text.map(|text| {
                print!("{}", dovy_hir::problems(&[dovy_syntax::parse(&text)]));
                ExitCode::SUCCESS
            })
            .map_err(Failure::from)
        }
        Command::Generated { file } => {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()));
            text.map(|text| {
                print!("{}", dovy_hir::generated(&[dovy_syntax::parse(&text)]));
                ExitCode::SUCCESS
            })
            .map_err(Failure::from)
        }
        Command::Interpret { path, args } => interpret(path.as_deref(), &args),
        Command::ScriptWorker { cache } => {
            script_worker::run(cache.as_deref()).map(|()| ExitCode::SUCCESS).map_err(Failure::from)
        }
        Command::BenchGate(args) => bench::run(&args).map_err(Failure::from),
        Command::Mir { path } => {
            PRINTS_MIR.store(true, std::sync::atomic::Ordering::Relaxed);
            frontend(path.as_deref(), &std::env::temp_dir()).map(|(_, program)| {
                print!("{program}");
                ExitCode::SUCCESS
            })
        }
        Command::MirText { path, cover, tests } => {
            PRINTS_MIR.store(true, std::sync::atomic::Ordering::Relaxed);
            let lowered = if tests {
                test_view(path.as_deref(), &std::env::temp_dir())
            } else {
                frontend(path.as_deref(), &std::env::temp_dir()).map(|(_, program)| program)
            };
            lowered.map(|mut program| {
                if !cover.is_empty() {
                    dovy_mir::opt::cover(&mut program, &|file| cover.contains(&file));
                }
                print!("{}", mirtext::write(&program));
                ExitCode::SUCCESS
            })
        }
        Command::MirVerify { path, mutant, out } => {
            frontend(path.as_deref(), &std::env::temp_dir()).and_then(|(_, mut program)| {
                let report = mirmutant::run(&mut program, mutant);
                if let Some(out) = out {
                    std::fs::write(&out, mirtext::write(&program))
                        .map_err(|e| Failure::from(format!("cannot write {}: {e}", out.display())))?;
                }
                print!("{report}");
                Ok(ExitCode::SUCCESS)
            })
        }
        Command::LlvmIr { path, target, parts, object, release, mixed, explain, pgo } => {
            PRINTS_MIR.store(true, std::sync::atomic::Ordering::Relaxed);
            // A microcontroller's program is not the same code (23.8).
            if let Some(t) = target.as_deref().filter(|t| targets::board(t)) {
                dovy_hir::facts::set_target(Some(targets::name_of(t).to_string()));
            }
            frontend(path.as_deref(), &std::env::temp_dir()).and_then(|(unit, program)| {
                let triple = match &target {
                    Some(t) => t.parse::<dovy_codegen::Triple>().map_err(|e| Failure::from(format!("{t}: {e}")))?,
                    None => dovy_codegen::Triple::host(),
                };
                let dot = dovy_codegen_llvm::dot_features(None, &triple);
                println!("; dot {} {} {}", u8::from(dot.vnni512), u8::from(dot.vnni256), u8::from(dot.sdot));
                if !pgo.is_empty() {
                    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
                    let files = pgo::recordings(&pgo, &cwd)?.ok_or_else(|| "not a recording".to_string())?;
                    print!("{}", pgo::sampled(&program, &files, false)?.text);
                    let mut options = dovy_codegen::Options::new("module");
                    options.profile = dovy_codegen::Profile::Samples { data: PathBuf::new(), hot: Default::default() };
                    let ir = dovy_codegen_llvm::emit_ir_with(&program, &triple, &options)
                        .map_err(|e| Failure::from(e.to_string()))?;
                    print!("; IR\n{ir}");
                    return Ok(ExitCode::SUCCESS);
                }
                match parts {
                    None if mixed => {
                        let out = object.as_ref().ok_or_else(|| Failure::from("--mixed needs --object".to_string()))?;
                        let mut functions = vec![false; program.functions.len()];
                        for f in optimized_functions(&unit, &program) {
                            functions[f] = true;
                        }
                        let part = dovy_codegen::Part { index: 1, count: 2, functions, all_release: false };
                        let mut options = dovy_codegen::Options::new("module");
                        options.part = Some(part.clone());
                        let ir = dovy_codegen_llvm::emit_ir_with(&program, &triple, &options)
                            .map_err(|e| Failure::from(e.to_string()))?;
                        print!("{ir}");
                        llvm_object(&program, &triple, Some(part), true, explain.as_deref(), out)?;
                    }
                    None => {
                        let ir =
                            dovy_codegen_llvm::emit_ir(&program, &triple).map_err(|e| Failure::from(e.to_string()))?;
                        print!("{ir}");
                        if let Some(out) = &object {
                            llvm_object(&program, &triple, None, release, explain.as_deref(), out)?;
                        }
                    }
                    Some(count) => {
                        let count = count.max(2);
                        for (index, functions) in split_functions(&program, count).into_iter().enumerate() {
                            let mut options = dovy_codegen::Options::new("module");
                            let part = dovy_codegen::Part { index, count, functions, all_release: true };
                            options.part = Some(part.clone());
                            let ir = dovy_codegen_llvm::emit_ir_with(&program, &triple, &options)
                                .map_err(|e| Failure::from(e.to_string()))?;
                            println!("; part {index}");
                            print!("{ir}");
                            if let Some(out) = &object {
                                let mut name = out.clone().into_os_string();
                                name.push(format!(".{index}"));
                                llvm_object(
                                    &program,
                                    &triple,
                                    Some(part),
                                    release,
                                    explain.as_deref(),
                                    &PathBuf::from(name),
                                )?;
                            }
                        }
                    }
                }
                Ok(ExitCode::SUCCESS)
            })
        }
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

/// `dovy llvm-ir --object`: the object of a program, or of one part of
/// it, as the LLVM backend builds it.
fn llvm_object(
    program: &dovy_mir::Program,
    triple: &dovy_codegen::Triple,
    part: Option<dovy_codegen::Part>,
    release: bool,
    explain: Option<&Path>,
    out: &Path,
) -> Result<(), Failure> {
    use dovy_codegen::Backend as _;
    let mut options = dovy_codegen::Options::new("module");
    options.target = Some(triple.clone());
    options.part = part;
    options.explain = explain.map(Path::to_path_buf);
    if release {
        options.opt = dovy_codegen::OptLevel::Release;
    }
    let bytes = dovy_codegen_llvm::Llvm.compile(program, &options).map_err(|e| Failure::from(e.to_string()))?;
    std::fs::write(out, bytes).map_err(|e| Failure::from(format!("cannot write {}: {e}", out.display())))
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
    /// An empty message: a program the command ran reported it already.
    fn from(m: String) -> Self {
        if m.is_empty() {
            return Failure::Reported;
        }
        Failure::Message(m)
    }
}

/// Build for `triple` from now on (`--target`, chapter 23.4): check that
/// this `dovy` carries its runtime and that its toolchain is there, before
/// any work.
pub(crate) fn select_target(triple: &str) -> Result<(), Failure> {
    targets::select(triple);
    targets::runtime(triple)?;
    toolchain::current()?;
    dovy_hir::foreign::set_long_is_32(triple.contains("windows"));
    dovy_hir::facts::set_target(Some(targets::name_of(triple).to_string()));
    Ok(())
}

/// `Target.cpuHas(name)` (chapter 23.4): the features of the processor
/// `--cpu` names, or of the target's baseline, in release builds; none in
/// dev builds.
pub(crate) fn set_cpu_features(release: bool, cpu: Option<&str>) {
    let features = if release { dovy_codegen_llvm::cpu_features(cpu, &targets::current_parsed()) } else { Vec::new() };
    dovy_hir::facts::set_cpu_features(features);
}

/// The bytes of `Simd<T, auto>` (27.5) on `target` with `--cpu`: 32 where
/// the processor has AVX2, 16 for SSE and NEON. AVX-512 machines get 32
/// too, as compilers prefer there.
fn vector_bytes(target: &str, cpu: Option<&str>) -> u32 {
    if !target.contains("x64") && !target.contains("x86_64") {
        return 16;
    }
    // 64-byte vectors where AVX-512 runs at full speed: AMD's Zen 4 and
    // later, Intel's from Sapphire Rapids (with AVX-512 FP16), and
    // `x86-64-v4`, which asks for AVX-512 by name.
    const AVX512: &[&str] = &[
        "x86-64-v4",
        "znver4",
        "znver5",
        "sapphirerapids",
        "emeraldrapids",
        "graniterapids",
        "graniterapids-d",
        "diamondrapids",
    ];
    let avx512 = match cpu {
        None => false,
        Some("native") => native_avx512(),
        Some(c) => AVX512.contains(&c),
    };
    if avx512 {
        return 64;
    }
    let avx2 = match cpu {
        None => false,
        Some("native") => native_avx2(),
        Some(c) => {
            const AVX2: &[&str] = &[
                "x86-64-v3",
                "x86-64-v4",
                "haswell",
                "core-avx2",
                "broadwell",
                "skylake",
                "skylake-avx512",
                "skx",
                "cascadelake",
                "cooperlake",
                "cannonlake",
                "icelake-client",
                "icelake-server",
                "rocketlake",
                "tigerlake",
                "sapphirerapids",
                "alderlake",
                "raptorlake",
                "meteorlake",
                "arrowlake",
                "arrowlake-s",
                "lunarlake",
                "pantherlake",
                "graniterapids",
                "graniterapids-d",
                "emeraldrapids",
                "sierraforest",
                "grandridge",
                "clearwaterforest",
                "gracemont",
                "bdver4",
                "znver1",
                "znver2",
                "znver3",
                "znver4",
                "znver5",
            ];
            AVX2.contains(&c)
        }
    };
    if avx2 { 32 } else { 16 }
}

#[cfg(target_arch = "x86_64")]
fn native_avx2() -> bool {
    std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
}

#[cfg(not(target_arch = "x86_64"))]
fn native_avx2() -> bool {
    false
}

/// AVX-512 on a processor that keeps its clock with it: AMD's, or Intel's
/// with AVX-512 FP16 (Sapphire Rapids and later).
#[cfg(target_arch = "x86_64")]
fn native_avx512() -> bool {
    if !(std::arch::is_x86_feature_detected!("avx512f") && std::arch::is_x86_feature_detected!("avx512bw")) {
        return false;
    }
    let amd = std::fs::read_to_string("/proc/cpuinfo").is_ok_and(|s| s.contains("AuthenticAMD"));
    amd || std::arch::is_x86_feature_detected!("avx512fp16")
}

#[cfg(not(target_arch = "x86_64"))]
fn native_avx512() -> bool {
    false
}

/// The files of a project's unit laid out for the compiler written in
/// Dovy (`dovy unit`): `files/N.dovy`, `layout.txt` with a `library` line,
/// a `scope` line per project (prefix, name, migrated, Python module and
/// its dependencies as `key=prefix`, its features and modules, separated by
/// tabs) and a `file` line
/// per file (its project, its package, how messages name it and whether
/// it may be a script), and `signatures.txt`.
fn write_unit(path: &Path, out: &Path, build: bool) -> Result<(), String> {
    // With the dev-dependencies, as `dovy test` resolves them, so that the
    // lockfile stays as it is; `--build` gives what `dovy build` compiles.
    let deps = project::DepOptions { dev: !build, ..deps_options() };
    let unit = project::load(Some(path), targets::current(), &std::env::temp_dir(), &deps)?;
    let files = out.join("files");
    std::fs::create_dir_all(&files).map_err(|e| format!("cannot create {}: {e}", files.display()))?;
    let library = unit.library || unit.package_only;
    let mut layout = format!("library {}\n", u8::from(library));
    for s in &unit.scopes {
        let deps: Vec<String> = s.deps.iter().map(|(k, v)| format!("{k}={v}")).collect();
        layout.push_str(&format!(
            "scope {}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            s.prefix,
            s.name,
            u8::from(s.migrated),
            // 1 for a Python module, 2 for a Java library.
            if s.java_module { 2 } else { u8::from(s.python_module) },
            deps.join(","),
            s.features.join(","),
            s.off.join(","),
            // `=a,b`: what the manifest declares; empty without one.
            s.known_features.as_ref().map(|k| format!("={}", k.join(","))).unwrap_or_default(),
            // `a=b,c;d=`: its modules and what each may import.
            s.modules.iter().map(|(k, v)| format!("{k}={}", v.join(","))).collect::<Vec<_>>().join(";"),
            // `scikit-learn=only,*=false`: Dovy's own libraries (15.10).
            s.native.join(",")
        ));
    }
    for (i, f) in unit.files.iter().enumerate() {
        let scope = unit.file_scope.get(i).copied().unwrap_or(0);
        layout.push_str(&format!(
            "file {scope}\t{}\t{}\t{}\t{}\n",
            f.package,
            u8::from(test::is_test_file(&unit, f)),
            f.display,
            u8::from(f.script)
        ));
        let at = files.join(format!("{i}.dovy"));
        std::fs::write(&at, &f.text).map_err(|e| format!("cannot write {}: {e}", at.display()))?;
    }
    let write = |name: &str, text: &str| {
        std::fs::write(out.join(name), text).map_err(|e| format!("cannot write {}: {e}", out.join(name).display()))
    };
    // The features enabled, which compile-time code reads (12.7).
    let features = dovy_hir::facts::features();
    if !features.is_empty() {
        layout.push_str(&format!("features {}\n", features.join(",")));
    }
    // `[lints] unproved-condition` (32.8).
    if let Some(deny) = unit.scopes.first().and_then(|s| s.unproved) {
        layout.push_str(if deny { "unproved deny\n" } else { "unproved warn\n" });
    }
    // What `embed` and `embedBytes` read (13.4), by file and path.
    let embeds = project::embeds(&unit);
    let mut read: Vec<_> = embeds.iter().collect();
    read.sort_by(|a, b| a.0.cmp(b.0));
    for ((file, path), got) in read {
        let shown = match got {
            Ok(bytes) => format!("+{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()),
            Err(why) => format!("-{why}"),
        };
        layout.push_str(&format!("embed {file}\t{path}\t{shown}\n"));
    }
    dovy_hir::embed::set_embeds(embeds);
    // The migrations, which repositories are checked against (24.6).
    if !unit.migrations.is_empty() {
        let dir = out.join("migrations");
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        for (i, (name, text)) in unit.migrations.iter().enumerate() {
            layout.push_str(&format!("migration {name}\n"));
            let at = dir.join(format!("{i}.sql"));
            std::fs::write(&at, text).map_err(|e| format!("cannot write {}: {e}", at.display()))?;
        }
    }
    dovy_hir::schema::set_migrations(unit.migrations.clone());
    write("layout.txt", &layout)?;
    let parses = unit.parses();
    let packages: Vec<&str> = unit.files.iter().map(|f| f.package.as_str()).collect();
    write(
        "signatures.txt",
        &dovy_hir::project_signatures(&parses, &packages, &unit.file_scope, &unit.scopes, library),
    )?;
    // What `dovy db diff` would write (24.6).
    if !unit.migrations.is_empty() {
        let diff = match dovy_hir::schema_diff(&parses, &unit.migrations, "") {
            Ok((up, down)) => {
                let mut text: String = up.iter().map(|l| format!("{l}\n")).collect();
                if !down.is_empty() {
                    text.push_str("-- down\n");
                    text.extend(down.iter().map(|l| format!("{l}\n")));
                }
                text
            }
            Err(e) => format!("error: {e}\n"),
        };
        write("schema-diff.txt", &diff)?;
    }
    write("problems.txt", &dovy_hir::project_problems(&parses, &packages, &unit.file_scope, &unit.scopes, library))?;
    write("bodies.txt", &dovy_hir::project_bodies(&parses, &packages, &unit.file_scope, &unit.scopes, library, None))?;
    write("warnings.txt", &dovy_hir::project_warnings(&parses, &packages, &unit.file_scope, &unit.scopes, library))?;
    // As `dovy test` checks it, without its generated runner.
    let test_files: Vec<bool> = unit.files.iter().map(|f| test::is_test_file(&unit, f)).collect();
    let view = dovy_hir::testing::TestView { test_files, runner: None };
    write(
        "test-bodies.txt",
        &dovy_hir::project_bodies(&parses, &packages, &unit.file_scope, &unit.scopes, library, Some(&view)),
    )
}

/// Parse and lower: everything before code generation.
/// How the prelude's file is named in messages and debug information.
const PRELUDE_NAME: &str = "<prelude>";

/// The help under a generic function whose instances have no end.
const ENDLESS_HELP: &str = "a generic function is compiled once for each type it is called with, so one that calls itself with a larger type each time has no last copy; give it the growing value as a `dyn` trait value or a class";

/// The MIR of a project as `dovy test` lowers it, without the runner.
fn test_view(path: Option<&Path>, single_out: &Path) -> Result<dovy_mir::Program, Failure> {
    let deps = project::DepOptions { dev: true, ..deps_options() };
    let unit = project::load(path, targets::current(), single_out, &deps)?;
    let test_files: Vec<bool> = unit.files.iter().map(|f| test::is_test_file(&unit, f)).collect();
    let view = dovy_hir::testing::TestView { test_files, runner: None };
    check_and_lower(&unit, Some(&view), None)
}

fn frontend(path: Option<&Path>, single_out: &Path) -> Result<(project::Unit, dovy_mir::Program), Failure> {
    let unit = timings::time("load", || project::load(path, targets::current(), single_out, &deps_options()))?;
    let program = check_and_lower(&unit, None, None)?;
    Ok((unit, program))
}

/// Check `unit`, as the test view when `tests` is given, and lower it to
/// MIR, printing the diagnostics.
/// The byte offset of a line and column (both from 1, the column in
/// characters) of `text`.
fn offset_of(text: &str, line: usize, col: usize) -> usize {
    let start: usize = text.split_inclusive('\n').take(line.saturating_sub(1)).map(str::len).sum();
    let rest = &text[start.min(text.len())..];
    start + rest.char_indices().nth(col.saturating_sub(1)).map_or(rest.len(), |(i, _)| i)
}

/// The file in its project, checked: the unit, its HIR and the file's
/// index in the unit.
fn checked_file(file: &Path) -> Result<(project::Unit, dovy_hir::Hir, usize), Failure> {
    let wanted = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let load = |path: &Path| project::load(Some(path), targets::current(), &std::env::temp_dir(), &deps_options());
    // A source of a project is read with the project, whose packages,
    // dependencies and configuration it uses; any other file by itself.
    let project = wanted
        .parent()
        .and_then(|dir| project::find_root(dir).ok())
        .filter(|r| std::fs::canonicalize(r).is_ok_and(|r| wanted.starts_with(r.join("src"))));
    let unit = match project {
        Some(root) => load(&root)?,
        None => load(file)?,
    };
    let parses = unit.parses();
    let packages: Vec<&str> = unit.files.iter().map(|f| f.package.as_str()).collect();
    let (hir, _) = dovy_hir::check_view(&parses, &packages, &unit.file_scope, &unit.scopes, None, unit.library);
    let at = unit
        .files
        .iter()
        .position(|f| std::fs::canonicalize(&f.path).unwrap_or_else(|_| f.path.clone()) == wanted)
        .unwrap_or(0);
    if at >= unit.files.len() {
        return Err(Failure::from(format!("{} has no code", file.display())));
    }
    Ok((unit, hir, at))
}

/// `dovy explain wrappers FILE` and `dovy explain annotations [FILE]`
/// (13.6), and `dovy explain security [FILE]` (24.12), the routes of the
/// whole program and who may call each.
fn explain(what: &str, file: Option<&Path>) -> Result<ExitCode, Failure> {
    if !["wrappers", "security", "annotations"].contains(&what) {
        return Err(Failure::from(format!(
            "`dovy explain` explains `wrappers`, `security` or `annotations`, not `{what}`"
        )));
    }
    if what == "wrappers" && file.is_none() {
        return Err(Failure::from(
            "`dovy explain wrappers` takes a file: `dovy explain wrappers src/main.dovy`".to_string(),
        ));
    }
    let (unit, hir, at) = checked_file(file.unwrap_or(Path::new(".")))?;
    if what == "annotations" {
        let shown: Vec<&str> = unit.files.iter().map(|f| f.display.as_str()).collect();
        let mine: Vec<bool> = (0..unit.files.len()).map(|i| unit.file_scope.get(i).is_none_or(|s| *s == 0)).collect();
        let all = unit.root.as_deref().map(config::all_switches).transpose()?.unwrap_or_default();
        print!("{}", dovy_hir::switches::annotation_list(&hir, &shown, &mine, &all));
        return Ok(ExitCode::SUCCESS);
    }
    if what == "security" {
        let texts: Vec<&str> = unit.files.iter().map(|f| f.text.as_str()).collect();
        let mine: Vec<bool> = unit
            .files
            .iter()
            .map(|f| f.package != "std" && !f.package.starts_with("std.") && !f.package.contains(".std."))
            .collect();
        print!("{}", dovy_hir::route_list(&hir, &texts, &mine));
        return Ok(ExitCode::SUCCESS);
    }
    print!("{}", dovy_hir::wrapper_list(&hir, at, &unit.files[at].text));
    Ok(ExitCode::SUCCESS)
}

/// `dovy audit [PATH]` (13.6, 18.11).
fn audit(path: Option<&Path>) -> Result<ExitCode, Failure> {
    let (unit, hir, _) = checked_file(path.unwrap_or(Path::new(".")))?;
    let files: Vec<(&str, &str)> = unit.files.iter().map(|f| (f.display.as_str(), f.text.as_str())).collect();
    let packages: Vec<&str> = unit.files.iter().map(|f| f.package.as_str()).collect();
    print!("{}", dovy_hir::named::trusted(&hir, &files, &packages));
    Ok(ExitCode::SUCCESS)
}

/// `dovy expand`: the file in its project, checked, with the members its
/// annotations generated.
fn expand(file: &Path) -> Result<ExitCode, Failure> {
    let (unit, hir, at) = checked_file(file)?;
    let f = &unit.files[at];
    let mine: Vec<_> = hir
        .quoted
        .iter()
        .filter(|(adt, ..)| hir.funcs[hir.adts[adt.0 as usize].ctor.0 as usize].span.file == at)
        .cloned()
        .collect();
    let mut out = dovy_hir::expansion(&f.text, &hir, at, &mine);
    let wrapped = dovy_hir::expanded_wrappers(&hir, at, &f.text);
    if !wrapped.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    print!("{out}{wrapped}");
    Ok(ExitCode::SUCCESS)
}

/// Set by the commands that print the MIR to be compared with what the
/// compiler written in Dovy lowers: they write no generated file, whose
/// path is the machine's, and keep generated code at what asked for it.
static PRINTS_MIR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn check_and_lower(
    unit: &project::Unit,
    tests: Option<&dovy_hir::testing::TestView>,
    mut cell: Option<&mut jupyter_live::Check>,
) -> Result<dovy_mir::Program, Failure> {
    // The prelude comes after the package's files (see `check_package`).
    let mut sources: Vec<diag::Source> =
        unit.files.iter().map(|f| diag::Source { path: &f.display, text: &f.text }).collect();
    sources.push(diag::Source { path: PRELUDE_NAME, text: dovy_hir::PRELUDE });
    let parses = unit.parses();

    let packages: Vec<&str> = unit.files.iter().map(|f| f.package.as_str()).collect();

    // Syntax errors come back with the type errors, in source order.
    dovy_hir::schema::set_migrations(unit.migrations.clone());
    dovy_hir::embed::set_embeds(project::embeds(unit));
    if dovy_hir::facts_report::marks_no_fail(unit.files.iter().map(|f| f.text.as_str()).zip(&parses)) {
        dovy_hir::facts_report::prove_checks();
    }
    // The code the compiler writes for annotations (`@Data`, `@Builder`,
    // `@Derive`) is written as a file beside the output, and has its
    // positions there: a debugger shows it and steps through it (20.2). A
    // notebook's cell is checked piece by piece and keeps the old places.
    let writes_generated = cell.is_none() && !PRINTS_MIR.load(std::sync::atomic::Ordering::Relaxed);
    dovy_hir::GENERATED_FILE.store(writes_generated, std::sync::atomic::Ordering::Relaxed);
    let (hir, diags) = timings::time("check", || {
        dovy_hir::check_view(
            &parses,
            &packages,
            &unit.file_scope,
            &unit.scopes,
            tests,
            unit.library || unit.package_only,
        )
    });
    let generated_path = unit.out_dir.join("generated").join(format!("{}.generated.dovy", unit.name));
    let generated_shown = generated_path.display().to_string();
    let generated_text = if writes_generated { hir.generated_file.clone() } else { String::new() };
    if !generated_text.is_empty() {
        // Written only when it changed, so that a debugger's view of it
        // and the build's fingerprint stay as they are.
        if std::fs::read_to_string(&generated_path).ok().as_deref() != Some(generated_text.as_str()) {
            let _ = generated_path.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(&generated_path, &generated_text);
        }
        sources.push(diag::Source { path: &generated_shown, text: &generated_text });
    }
    // A cell of a notebook's session (18.7) may be built again without
    // the values it cannot keep.
    if let Some(c) = &mut cell
        && (c.refuses(&diags) || (diags.is_empty() && !c.accepts(&hir)))
    {
        return Err(Failure::Reported);
    }
    if diags.is_empty() && !hir.switch_problems.is_empty() {
        return Err(Failure::from(hir.switch_problems.join("\nerror: ")));
    }
    if diags.is_empty() {
        MANIFEST.with(|m| *m.borrow_mut() = dovy_hir::manifest::cluster_manifest(&hir));
        emitted::checked(&hir.resources);
        for d in hir.warnings.iter().filter(|d| !unit.files.get(d.file).is_some_and(|f| f.generated)) {
            // An import that only the file's documentation examples use
            // is used (18.6).
            let for_examples =
                unit.files.get(d.file).is_some_and(|f| docexamples::import_for_examples(&f.text, &d.message));
            if for_examples || cell.as_ref().is_some_and(|c| !c.shows(d)) {
                continue;
            }
            WARNED.with(|w| w.set(true));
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
        // The configuration files, against the program's configuration
        // types (24.3).
        if let Some(root) = &unit.root {
            let srcs: Vec<config::meta::Source> = parses
                .iter()
                .enumerate()
                .map(|(i, p)| config::meta::Source {
                    root: p.syntax(),
                    library: unit.files.get(i).is_some_and(|f| f.display.starts_with("<std>/")),
                })
                .collect();
            let meta = config::meta::collect(&hir, &srcs);
            if config_problems(&config::check_project(&meta, root), root) > 0 {
                return Err(Failure::Reported);
            }
            // Each database a `@Published` type of this project names in
            // `to` is listed in its configuration (24.6), and so is each
            // one of a dependency's type that it publishes (its contracts
            // package's type whose `<type>Publication()` it calls).
            let listed = config::listed_subscribers(root);
            let own_text: String = unit
                .files
                .iter()
                .enumerate()
                .filter(|(i, _)| unit.file_scope.get(*i).copied().unwrap_or(0) == 0)
                .map(|(_, f)| f.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let mut found = Vec::new();
            for (i, f) in unit.files.iter().enumerate() {
                if !f.text.contains("@Published") {
                    continue;
                }
                let own = unit.file_scope.get(i).copied().unwrap_or(0) == 0;
                // A dependency's type is this project's publication when
                // its code creates it (`<type>Publication()`).
                let published: Vec<_> = dovy_hir::replicated::published_to(std::slice::from_ref(&parses[i]))
                    .into_iter()
                    .filter(|p| {
                        let mut f = p.0.clone();
                        if let Some(c) = f.get(0..1) {
                            f.replace_range(0..1, &c.to_lowercase());
                        }
                        own || own_text.contains(&format!("{f}Publication("))
                    })
                    .collect();
                let problems = config::unlisted_subscribers(&published, &listed);
                if !problems.is_empty() {
                    found.push((PathBuf::from(&f.display), f.text.clone(), problems));
                }
            }
            if config_problems(&found, root) > 0 {
                return Err(Failure::Reported);
            }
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
            .chain(
                (!generated_text.is_empty())
                    .then(|| dovy_mir::SourceFile { display: generated_shown.clone(), path: generated_shown.clone() }),
            )
            .collect();
        // Native targets are 64-bit; WebAssembly (4-byte pointers) arrives in Phase 7.
        let program = timings::time("lower", || {
            let session = cell.as_ref().map(|c| &c.lazy);
            dovy_mir::lower::lower_for(&hir, &[unit.name.as_str()], 8, files, &locate, session)
        });
        if std::env::var_os("DOVY_DUMP_MIR").is_some() {
            eprintln!("{program}");
        }
        // A generic function called with types that grow without end
        // (chapter 2.13).
        if let Some(e) = &program.endless {
            let file = (e.loc.file as usize).min(sources.len() - 1);
            let text = sources[file].text;
            let start = offset_of(text, e.loc.line as usize, e.loc.col as usize);
            let short = e.name.rsplit('.').next().unwrap_or(&e.name);
            let end = (start + short.len()).min(text.len());
            let end = if text.get(start..end) == Some(short) { end } else { start };
            eprint!(
                "{}",
                diag::render(&diag::Diagnostic {
                    source: &sources[file],
                    range: dovy_syntax::TextRange::new((start as u32).into(), (end as u32).into()),
                    message: &format!("`{short}` is called with types that grow without end: `{}`", e.ty),
                    help: Some(ENDLESS_HELP),
                })
            );
            eprintln!("error: could not compile `{}`: 1 error", unit.name);
            return Err(Failure::Reported);
        }
        // A generic Rust function used at types the bridge does not have:
        // once more, with the bridge made for them (chapter 15.4).
        if cell.is_none()
            && let Some(again) = rustbridge::with_uses(unit, &program)?
        {
            return check_and_lower(&again, tests, None);
        }
        // `@Kernel` functions (chapter 27.7), compiled for GPUs and put in
        // the program.
        let mut program = program;
        let refused = kernels::embed(&mut program);
        if !refused.is_empty() {
            for r in &refused {
                let file = (r.loc.file as usize).min(sources.len() - 1);
                let text = sources[file].text;
                let start = offset_of(text, r.loc.line as usize, r.loc.col as usize);
                eprint!(
                    "{}",
                    diag::render(&diag::Diagnostic {
                        source: &sources[file],
                        range: dovy_syntax::TextRange::new((start as u32).into(), (start as u32).into()),
                        message: &r.message,
                        help: Some(
                            "a kernel uses numbers, value types, `GpuSlice`, `math` and branches (chapter 27.7)"
                        ),
                    })
                );
            }
            let errors = refused.len();
            eprintln!("error: could not compile `{}`: {errors} error{}", unit.name, if errors == 1 { "" } else { "s" });
            return Err(Failure::Reported);
        }
        // The kernels of `[gpu] sources`, by the vendor's compilers.
        gpusources::embed(&mut program, &unit.gpu)?;
        // `@NoAlloc` and `@NoFail` (chapter 11.6), proved on the lowered
        // program.
        dovy_hir::effects::complete_report(|asked, paths| dovy_mir::effects::says(&program, asked, paths));
        let mut breaches = dovy_mir::effects::check(&mut program, dovy_hir::facts::bare_main());
        for b in &breaches {
            let f = &program.functions[b.func.0 as usize];
            let file = (f.loc.file as usize).min(sources.len() - 1);
            let text = sources[file].text;
            // The function's name, where its position is.
            let start = offset_of(text, f.loc.line as usize, f.loc.col as usize);
            let short = f.name.rsplit('.').next().unwrap_or(&f.name);
            let end = (start + short.len()).min(text.len());
            let end = if text.get(start..end) == Some(short) { end } else { start };
            // Or the call in it that is at fault.
            let (start, end) = match &b.at {
                Some(at) => {
                    let start = offset_of(text, at.line as usize, at.col as usize);
                    (start, start)
                }
                None => (start, end),
            };
            let d = diag::Diagnostic {
                source: &sources[file],
                range: dovy_syntax::TextRange::new((start as u32).into(), (end as u32).into()),
                message: &b.message,
                help: Some(&b.help),
            };
            eprint!("{}", if b.possible { diag::render_warning(&d) } else { diag::render(&d) });
        }
        breaches.retain(|b| !b.possible);
        if breaches.is_empty() {
            // Files, the network and other programs (chapter 23.8).
            if dovy_hir::facts::os() == "none"
                && chip_lacks(unit, &program, &sources, dovy_mir::reach::of_a_system(&program))
            {
                return Err(Failure::Reported);
            }
            return Ok(program);
        }
        let errors = breaches.len();
        eprintln!("error: could not compile `{}`: {errors} error{}", unit.name, if errors == 1 { "" } else { "s" });
        return Err(Failure::Reported);
    }
    let errors = diags.len();
    let most = probes::shown(SHOWN_ERRORS);
    for d in diags.iter().take(most) {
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
    if errors > most {
        eprintln!("... and {} more", errors - most);
    }
    eprintln!("error: could not compile `{}`: {errors} error{}", unit.name, if errors == 1 { "" } else { "s" });
    Err(Failure::Reported)
}

/// Print the problems of configuration files; the number of errors.
fn config_problems(found: &[(PathBuf, String, Vec<config::Problem>)], root: &Path) -> usize {
    let mut errors = 0;
    for (path, text, problems) in found {
        // Its parts joined by `/` on every system, as other messages do.
        let inside = path.strip_prefix(root).unwrap_or(path);
        let shown = match inside.is_relative() {
            true => inside.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"),
            false => inside.display().to_string(),
        };
        let source = diag::Source { path: &shown, text };
        for p in problems {
            let d = diag::Diagnostic { source: &source, range: p.range, message: &p.message, help: p.help.as_deref() };
            if p.severity == config::Severity::Error {
                errors += 1;
                eprint!("{}", diag::render(&d));
            } else {
                eprint!("{}", diag::render_warning(&d));
            }
        }
    }
    if errors > 0 {
        eprintln!("error: the configuration files have {errors} error{}", if errors == 1 { "" } else { "s" });
    }
    errors
}

#[derive(clap::Subcommand, Debug)]
enum ClusterAction {
    /// Print the cluster manifest of a project or file: its remote methods
    /// and tasks, and the shape of every value they send.
    Manifest { path: Option<PathBuf> },
    /// Compare two builds, each a project, a file or a saved manifest, and
    /// report what they would not agree on, with the direction.
    Check { old: PathBuf, new: PathBuf },
}

thread_local! {
    /// Whether this build printed a warning: such a build records no
    /// fingerprint, so that the next one runs and prints it again.
    static WARNED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The cluster manifest of the last program checked (chapter 29.8).
    static MANIFEST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// The cluster manifest of `path`: read when it is a saved one, else made
/// by checking the program.
fn manifest_of(path: &Path) -> Result<String, Failure> {
    if path.is_file()
        && let Ok(text) = std::fs::read_to_string(path)
        && dovy_hir::manifest::is_manifest(&text)
    {
        return Ok(text);
    }
    frontend(Some(path), &std::env::temp_dir())?;
    Ok(MANIFEST.with(|m| m.borrow().clone()))
}

/// `dovy cluster`.
fn cluster(action: &ClusterAction) -> Result<ExitCode, Failure> {
    match action {
        ClusterAction::Manifest { path } => {
            let path = path.clone().unwrap_or_else(|| PathBuf::from("."));
            print!("{}", manifest_of(&path)?);
            Ok(ExitCode::SUCCESS)
        }
        ClusterAction::Check { old, new } => {
            let found = dovy_hir::manifest::compare(&manifest_of(old)?, &manifest_of(new)?);
            if found.is_empty() {
                println!("the two builds agree on every remote method, task and value");
                return Ok(ExitCode::SUCCESS);
            }
            for f in &found {
                println!("{f}");
            }
            Ok(ExitCode::from(1))
        }
    }
}

/// `dovy check --watch`: check, then check again after each change, with
/// one incremental session (chapter 21.3), until interrupted.
fn watch(path: Option<&Path>) -> Result<ExitCode, Failure> {
    let mut session = dovy_hir::incremental::Session::new();
    session.only_checks = true;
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
            session.set_scripts(&unit.files.iter().map(|f| f.script).collect::<Vec<_>>());
            session.library = unit.library || unit.package_only;
            let (_, diags) = session.check(&refs);
            let took = start.elapsed();
            let mut sources: Vec<diag::Source> =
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

/// The workspace members `--group` or `-p` select, or that a build in a
/// workspace without a package of its own covers (chapter 12.6); `None`
/// for a build of one project or file.
pub(crate) fn workspace_members(
    path: Option<&Path>,
    group: Option<&str>,
    package: Option<&str>,
) -> Result<Option<Vec<PathBuf>>, String> {
    let dir = path.map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    if dir.extension().is_some_and(|e| e == "dovy") {
        if group.is_some() || package.is_some() {
            return Err("`--group` and `-p` choose members of a workspace, not a file".into());
        }
        return Ok(None);
    }
    // A name that is no folder would stand for the whole workspace above it.
    std::fs::metadata(&dir).map_err(|e| format!("cannot open {}: {e}", dir.display()))?;
    let dir = std::path::absolute(&dir).map_err(|e| e.to_string())?;
    let nearest = dir.ancestors().find(|d| d.join("dovy.toml").is_file());
    let virtual_root = nearest.is_some_and(dovy_pkg::workspace::is_virtual);
    if group.is_none() && package.is_none() && !virtual_root {
        return Ok(None);
    }
    let Some(ws) = dovy_pkg::workspace::find(&dir)? else {
        return Err(format!("`--group` and `-p` choose members of a workspace, and {} is in none", dir.display()));
    };
    let members = ws.select(group, package)?;
    if members.is_empty() {
        eprintln!(
            "warning: {} has no members yet",
            group.map_or("the workspace".to_string(), |g| format!("`--group {g}`"))
        );
    }
    Ok(Some(members))
}

/// Where a build keeps what later builds reuse: the folder of its
/// outputs, and for a member of a workspace the same folder under the
/// workspace's root, so that members share what they have in common
/// (chapter 12.6). The cache is keyed by content and written by renaming,
/// so members built at once share it safely.
fn cache_dir(unit: &project::Unit) -> PathBuf {
    let shared = unit.root.as_deref().and_then(|root| {
        let ws = dovy_pkg::workspace::root_of(root)?;
        Some(ws.join(unit.out_dir.strip_prefix(root).ok()?))
    });
    shared.unwrap_or_else(|| unit.out_dir.clone())
}

/// `dovy check --summaries`: what `--compatibility` compares of the bodies.
fn summaries(path: Option<&Path>) -> Result<ExitCode, Failure> {
    dovy_hir::effects::request_report(dovy_hir::effects::SUMMARIES);
    let mut unit = project::load(path, targets::current(), &std::env::temp_dir(), &deps_options())?;
    probes::add(&mut unit);
    check_and_lower(&unit, None, None)?;
    let text = dovy_hir::effects::take_report().unwrap_or_default();
    print!("{}", compat::with_paths(&text, &unit));
    Ok(ExitCode::SUCCESS)
}

/// `dovy check`: one project or file, or the selected members of a
/// workspace (12.6), each checked as if by `dovy check <member>` and
/// named on standard error before its problems. `--watch` and `--json`
/// follow one program: in a workspace they take one member.
fn check(
    path: Option<&Path>,
    (group, package, jobs, member): (Option<&str>, Option<&str>, Option<usize>, Option<&Path>),
    watching: bool,
    effects: Option<&str>,
    costs: Option<(&str, bool, bool)>,
    facts: Option<&str>,
    python_types: bool,
    json: bool,
) -> Result<ExitCode, Failure> {
    let one = |path: Option<&Path>| -> Result<ExitCode, Failure> {
        if watching {
            return watch(path);
        }
        if json && facts.is_none() {
            return fix::check_json(path);
        }
        if let Some(name) = effects {
            dovy_hir::effects::request_report(name);
        }
        if let Some((name, deep, counts)) = costs {
            dovy_hir::costs_report::request_report(name, deep, counts);
        }
        if let Some(name) = facts {
            dovy_hir::facts_report::request_report(name);
        }
        if python_types {
            dovy_hir::request_python_used();
        }
        // A folder of scripts (31.7).
        if let Some(dir) = path.filter(|p| p.join("script.toml").is_file()) {
            return match script_worker::check_folder(dir) {
                Ok(true) => Ok(ExitCode::SUCCESS),
                Ok(false) => Ok(ExitCode::from(1)),
                Err(e) => Err(Failure::from(e)),
            };
        }
        // What `--effects` and `--costs` say of the program depends on them.
        if effects.is_none() && costs.is_none() {
            dovy_hir::facts_report::only_check();
        }
        let checked = frontend(path, &std::env::temp_dir());
        if let Some(text) = dovy_hir::effects::take_report() {
            print!("{text}");
        }
        let (unit, program) = checked?;
        let source = |file: usize, line: usize| {
            let text = unit.files.get(file).map_or(dovy_hir::PRELUDE, |f| f.text.as_str());
            dovy_hir::costs_report::cut(text.lines().nth(line.wrapping_sub(1)).unwrap_or("").trim())
        };
        if let Some(text) = dovy_hir::costs_report::take_report(
            |f| unit.files.get(f).map_or("<prelude>".into(), |f| f.display.clone()),
            |name, file, line| dovy_mir::counts::report(&program, name, file, line, |l| source(file, l)),
        ) {
            print!("{text}");
        }
        let named: Vec<(&str, &str)> = unit.files.iter().map(|f| (f.display.as_str(), f.text.as_str())).collect();
        if json && let Some(found) = dovy_hir::facts_report::take_conditions(&named) {
            println!("{}", facts_json::text(&found, &named));
        }
        if let Some(text) = dovy_hir::facts_report::take_report(&named) {
            print!("{text}");
        }
        if let Some(used) = dovy_hir::take_python_used() {
            let files: Vec<(&str, &str)> = unit.files.iter().map(|f| (f.display.as_str(), f.text.as_str())).collect();
            print!("{}", pystubs::report(unit.root.as_deref(), &files, &used));
        }
        Ok(ExitCode::SUCCESS)
    };
    // One member, for the `dovy` checking the workspace.
    let alone = |m: &Path| match one(Some(m)) {
        Err(Failure::Message(e)) => {
            eprintln!("error: {}: {e}", m.display());
            Err(Failure::Reported)
        }
        other => other,
    };
    if let Some(m) = member {
        return alone(m);
    }
    let Some(members) = workspace_members(path, group, package)? else {
        return one(path);
    };
    if let [member] = members.as_slice() {
        return one(Some(member));
    }
    if watching || json {
        let option = if watching { "--watch" } else { "--json" };
        return Err(
            format!("`dovy check {option}` follows one program; choose a member of the workspace with `-p`").into()
        );
    }
    project::settle_workspace(&members, &deps_options());
    let jobs = members::jobs(jobs, members.len());
    let mut ok = true;
    if jobs > 1 {
        ok = members::each(&members, jobs, None, |m| Some(format!("Checking {}", m.display())))?;
    } else {
        for m in members {
            eprintln!("Checking {}", m.display());
            ok &= alone(&m).is_ok();
        }
    }
    if ok { Ok(ExitCode::SUCCESS) } else { Err(Failure::Reported) }
}

/// `dovy build`: one project or file, or the selected members of a
/// workspace, each built as if by `dovy build <member>`.
fn build_selected(args: &BuildArgs) -> Result<Vec<PathBuf>, Failure> {
    // One member, for the `dovy` building the workspace.
    if let Some(m) = &args.member {
        let mut one = args.clone();
        one.path = Some(m.clone());
        (one.group, one.package, one.member) = (None, None, None);
        return match build_recorded(&one) {
            Err(Failure::Message(e)) => {
                eprintln!("error: {}: {e}", m.display());
                Err(Failure::Reported)
            }
            other => other,
        };
    }
    let Some(members) = workspace_members(args.path.as_deref(), args.group.as_deref(), args.package.as_deref())? else {
        return build_recorded(args);
    };
    if args.output.is_some() && members.len() > 1 {
        return Err("`-o` names one output; build one member with `-p`".to_string().into());
    }
    project::settle_workspace(&members, &deps_options());
    let jobs = members::jobs(args.jobs, members.len());
    if jobs > 1 {
        // Each member says what it built.
        return if members::each(&members, jobs, None, |_| None)? { Ok(Vec::new()) } else { Err(Failure::Reported) };
    }
    // Each member says what it built when it is done, so the output is
    // the same however many are built at once.
    let mut ok = true;
    for m in members {
        let mut one = args.clone();
        one.member = Some(m);
        match build_selected(&one) {
            Ok(outputs) => {
                for out in outputs {
                    eprintln!("Built {}", out.display());
                }
            }
            Err(_) => ok = false,
        }
    }
    if ok { Ok(Vec::new()) } else { Err(Failure::Reported) }
}

/// One build, with `--cluster-manifest` the manifest of the program just
/// checked beside each output: each member of a workspace gets its own.
fn build_recorded(args: &BuildArgs) -> Result<Vec<PathBuf>, Failure> {
    let mut outputs = build(args, false)?;
    if args.cluster_manifest {
        for out in &outputs {
            let mut path = out.clone().into_os_string();
            path.push(".cluster-manifest");
            std::fs::write(&path, MANIFEST.with(|m| m.borrow().clone()))
                .map_err(|e| Failure::Message(format!("cannot write the cluster manifest: {e}")))?;
        }
    }
    // The files annotations emitted (13.9).
    if !outputs.is_empty() {
        outputs.extend(emitted::written());
    }
    Ok(outputs)
}

/// Whether the build of a single file is kept for the next run (18.7):
/// for `dovy run`, not for what watches or debugs, which builds where
/// it can rename and inspect what it built.
static KEEPS_SCRIPTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Build the program, or the C library, and say what was written: the
/// executable, or the library's files.
fn build(args: &BuildArgs, for_run: bool) -> Result<Vec<PathBuf>, Failure> {
    // `@When(profile = "release")` (chapter 12.7).
    dovy_hir::facts::set_release(args.release);
    if for_run && args.group.is_some() {
        return Err("`dovy run` runs one program; choose it with `-p`".to_string().into());
    }
    if for_run
        && args.package.is_some()
        && let Some(members) = workspace_members(args.path.as_deref(), None, args.package.as_deref())?
    {
        let mut one = args.clone();
        one.path = members.into_iter().next();
        one.package = None;
        return build(&one, true);
    }
    if let Some(name) = &args.target {
        let (triple, _) = targets::resolve(name)?;
        select_target(&triple)?;
        // `dovy run --watch` runs a program of another system under the
        // program that runs its tests (Wine for Windows, 19.12).
        let runs_here = hot::watching() && test::runner_program(&[]).is_ok_and(|r| !r.is_empty());
        // On a microcontroller, an emulator or a probe starts it, which is
        // known once the chip is.
        if for_run && targets::cross() && !runs_here && !targets::board(targets::current()) {
            return Err(format!(
                "`dovy run` runs programs for this machine ({}); build for {name} with `dovy build --target {name}`, \
                 then run the program there",
                targets::host_name()
            )
            .into());
        }
    }
    if args.prerender.is_some() && !targets::web(targets::current()) {
        return Err("`--prerender` is for a page: add `--target wasm32-web`".to_string().into());
    }
    if args.timings {
        timings::enable();
    }
    // A single file builds beside its output: in the working directory,
    // or where `-o` puts the executable, so that builds of one file to
    // two places never share their objects.
    let single_out = match &args.output {
        _ if for_run => run_dir(),
        Some(o) => {
            let dir = o.parent().filter(|p| !p.as_os_str().is_empty()).map(Path::to_path_buf);
            let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
            dir.map_or(cwd.clone(), |d| cwd.join(d))
        }
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    dovy_hir::foreign::set_vector_bytes(vector_bytes(targets::current(), args.cpu.as_deref()));
    set_cpu_features(args.release, args.cpu.as_deref());
    let mut unit = timings::time("load", || {
        project::load(args.path.as_deref(), targets::current(), &single_out, &deps_options())
    })?;
    board::select(targets::current(), args.chip.as_deref(), &unit.board)?;
    if for_run && targets::board(targets::current()) {
        let _ = STARTED_BY.set(test::runner_program(&unit.runners)?);
    }
    // A package without `src/main.dovy` is checked: it has nothing to
    // link (chapter 12.5).
    if unit.package_only {
        check_and_lower(&unit, None, None)?;
        if for_run {
            return Err(format!("`{}` is a package without src/main.dovy, which has nothing to run", unit.name).into());
        }
        eprintln!("Checked package `{}`", unit.name);
        return Ok(Vec::new());
    }
    if args.release {
        release_paths(&mut unit);
    }
    if for_run {
        // What a recording names its build by (33.4).
        *BUILD_IDENTITY.lock().unwrap_or_else(|e| e.into_inner()) = fingerprint::identity(args, &unit);
    }
    // The whole build is skipped when nothing it is made from changed.
    let planned = args.output.clone().unwrap_or(unit.executable.clone());
    let stamp = fingerprint::of(args, &unit, &planned);
    if let Some(stamp) = &stamp
        && stamp.fresh(&planned)
        && emitted::kept(&planned)
    {
        return Ok(vec![planned]);
    }
    // A single file `dovy run` runs is built where this process builds,
    // and its build is kept for the next run (18.7).
    let keeps = for_run && KEEPS_SCRIPTS.load(std::sync::atomic::Ordering::Relaxed);
    let kept = if keeps { scripts::kept(args, &unit) } else { None };
    if let Some(kept) = &kept
        && kept.fresh()
    {
        return Ok(vec![kept.exe.clone()]);
    }
    let program = check_and_lower(&unit, None, None)?;
    emitted::write(&match (&args.output, unit.library) {
        (Some(out), true) => out.join(&unit.name),
        (None, true) => unit.out_dir.join(&unit.name),
        _ => planned.clone(),
    })?;
    if args.cpu.as_deref() == Some("native") && targets::cross() {
        return Err("`--cpu native` is this machine's processor; name one for another target".to_string().into());
    }
    let extra = Extra {
        explain: args.explain.then(|| explain_path(&unit)),
        profile: profile(args, &unit, &program)?,
        cpu: args.cpu.clone(),
    };
    if unit.library {
        if matches!(extra.profile, dovy_codegen::Profile::Record(_)) {
            return Err("`--pgo record` records a program's runs; a C library has none of its own".to_string().into());
        }
        if for_run {
            return Err(format!(
                "`{}` is a C library, which has nothing to run; build it with `dovy build`, or test it with `dovy test`",
                unit.name
            )
            .into());
        }
        let (object, runtime, _held) = timings::time("codegen", || emit_object(&unit, &program, args.release, &extra))?;
        if let Some(path) = &extra.explain {
            eprintln!("explain: {}", path.display());
        }
        let out = args.output.clone().unwrap_or(unit.out_dir.clone());
        let libs = link_libs(&unit, extra.cpu.as_deref().filter(|_| args.release))?;
        if let Some(ext) = &unit.python_module {
            return Ok(python::build_extension(
                unit.python_home.as_ref(),
                ext,
                &object,
                &runtime,
                &unit.name,
                &out,
                &libs,
            )
            .map_err(|e| format!("{}{}", e.trim_end(), unit.c_libs.hints(None)))?);
        }
        let mut written = clib::build(&object, &runtime, &unit.name, &program, &unit.files, &out, &libs)
            .map_err(|e| format!("{}{}", e.trim_end(), unit.c_libs.hints(None)))?;
        if let Some(lib) = &unit.java_lib {
            // The jar holds the shared library, the second file written.
            let native = written
                .get(1)
                .cloned()
                .ok_or_else(|| "the C library of the Java library was not written".to_string())?;
            let mut files = vec![native.clone()];
            if let Some(c) = &lib.jni {
                let java_dir = out.join("java");
                std::fs::create_dir_all(&java_dir).map_err(|e| format!("cannot create {}: {e}", java_dir.display()))?;
                let glue = java::jni_library(c, &unit.name, &native, &java::jdk_bin(lib.release)?, &java_dir)?;
                files.push(glue.clone());
                written.push(glue);
            }
            // A build for another target of the jar stops here.
            if std::env::var_os("DOVY_JAVA_NATIVE_ONLY").is_some() {
                return Ok(written);
            }
            let host = targets::name_of(targets::current()).to_string();
            let mut natives = vec![(host.clone(), files)];
            let root = unit.root.clone().unwrap_or_else(|| PathBuf::from("."));
            for t in &lib.targets {
                if *t != host && !natives.iter().any(|(n, _)| n == t) {
                    natives.push((t.clone(), java::cross_natives(&root, t, args.release, &unit.name)?));
                }
            }
            // Android's libraries go in the AAR, the others in the jar.
            let (android, desktop): (Vec<_>, Vec<_>) =
                natives.into_iter().partition(|(t, _)| t.starts_with("android-"));
            let jar = java::build_jar(lib, &unit.name, &desktop, &out)?;
            written.extend(jar);
            if !android.is_empty() {
                written.push(java::build_aar(lib, &android, &out)?);
            }
            return Ok(written);
        }
        let go = gobridge::go_package(unit.root.as_deref(), &unit.name, &written, &out, &libs)?;
        written.extend(go);
        return Ok(written);
    }
    let exe = args.output.clone().unwrap_or(unit.executable.clone());
    emit(&unit, &program, &exe, args.release, &extra)?;
    if let Some(size) = &args.prerender {
        timings::time("prerender", || web::prerender(args.path.as_deref(), size, &unit.out_dir, &exe))?;
    }
    if args.release {
        python::ship(&unit, &exe)?;
        if let Some(p) = unit.python_home.as_ref().filter(|_| python::used(&unit)) {
            python::ship_interpreter(p, &exe)?;
        }
    }
    if !for_run {
        record(args, &unit, &program, &exe)?;
    }
    if let Some(stamp) = &stamp
        && !WARNED.with(|w| w.get())
    {
        stamp.write(&exe);
    }
    if let Some(kept) = &kept
        && !WARNED.with(|w| w.get())
    {
        kept.keep(&exe);
    }
    eprint!("{}", timings::report(&unit.name));
    if let Some(path) = &extra.explain {
        eprintln!("explain: {}", path.display());
    }
    if args.size_report || (args.release && unit.size_budget.is_some()) {
        let packages: Vec<String> = unit.files.iter().map(|f| f.package.clone()).collect();
        let (report, size) = size::report(&exe, &program, &unit.name, &packages)?;
        if args.size_report {
            print!("{report}");
        }
        if let Some(budget) = unit.size_budget.filter(|_| args.release)
            && size > budget
        {
            return Err(format!(
                "`{}` is {} bytes, over its size budget of {budget} bytes ([profile.release] size-budget); `dovy build --release --size-report` shows what it holds",
                unit.name, size
            )
            .into());
        }
    }
    if let dovy_codegen::Profile::Record(dir) = &extra.profile {
        eprintln!(
            "pgo: each run writes its profile into {}; then build with `--release --pgo {}`",
            dir.display(),
            dir.display()
        );
    }
    Ok(vec![exe])
}

/// The bill of materials and provenance of a build (chapter 18.12):
/// release builds write CycloneDX unless `--sbom` says otherwise.
fn record(args: &BuildArgs, unit: &project::Unit, program: &dovy_mir::Program, exe: &Path) -> Result<(), Failure> {
    let format = match &args.sbom {
        Some(f) => sbom::Format::parse(f)?,
        None if args.release => sbom::Format::CycloneDx,
        None => sbom::Format::None,
    };
    let opts = sbom_options(args.release, args.cpu.as_deref(), args.pgo.first().map(String::as_str));
    sbom::write(unit, program, exe, format, &opts)?;
    if args.provenance {
        let command: Vec<String> = std::env::args().skip(1).collect();
        sbom::provenance(unit, exe, &opts, &command)?;
    }
    Ok(())
}

/// What `--pgo` asks for. Recordings go to `target/pgo` in a project, and
/// to `<name>.pgo` beside a single file; a recording or a raw profile is
/// merged into the build directory first. Recordings of `dovy profile cpu`
/// are made into a profile of `program` there.
fn profile(
    args: &BuildArgs,
    unit: &project::Unit,
    program: &dovy_mir::Program,
) -> Result<dovy_codegen::Profile, Failure> {
    let Some(pgo) = args.pgo.first() else { return Ok(dovy_codegen::Profile::None) };
    if !args.release {
        return Err("`--pgo` is for release builds: add `--release`".to_string().into());
    }
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    let auto = args.pgo == ["auto"];
    let given = if auto { Some(Vec::new()) } else { pgo::recordings(&args.pgo, &cwd)? };
    if let Some(mut files) = given {
        let target = targets::current();
        if targets::small(target) || targets::board(target) {
            return Err(format!("`--pgo` with a recording is not supported for {}", targets::name_of(target)).into());
        }
        if auto {
            let Some(root) = &unit.root else {
                return Err("`--pgo auto` runs the `bench` blocks of a project, and a single file has none; give a recording of `dovy profile cpu` instead".to_string().into());
            };
            files = pgo::benchmarks(&cwd.join(root), deps_options().offline)?;
        }
        let found = pgo::sampled(program, &files, auto)?;
        let path = cwd.join(&unit.out_dir).join(format!("{}.samples.prof", unit.name));
        std::fs::create_dir_all(&unit.out_dir)
            .and_then(|()| std::fs::write(&path, &found.text))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        return Ok(dovy_codegen::Profile::Samples { data: path, hot: found.hot });
    }
    match pgo.as_str() {
        "record" => {
            let dir = match &unit.root {
                Some(root) => root.join("target/pgo"),
                None => {
                    let file = args.path.clone().unwrap_or_default();
                    let parent = file.parent().map(Path::to_path_buf).unwrap_or_default();
                    parent.join(format!("{}.pgo", unit.name))
                }
            };
            let dir = cwd.join(dir);
            std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
            Ok(dovy_codegen::Profile::Record(dir))
        }
        path => {
            std::fs::create_dir_all(&unit.out_dir)
                .map_err(|e| format!("cannot create {}: {e}", unit.out_dir.display()))?;
            let merged = unit.out_dir.join(format!("{}.profdata", unit.name));
            let data = dovy_codegen_llvm::merge_profiles(&cwd.join(path), &merged).map_err(|e| e.to_string())?;
            Ok(dovy_codegen::Profile::Use(data))
        }
    }
}

/// Where `--explain` writes its report: beside the executable.
fn explain_path(unit: &project::Unit) -> PathBuf {
    unit.executable.with_file_name(format!("{}.explain.txt", unit.name))
}

/// Release builds go beside dev builds: `target/release` in a project,
/// `target/<target>/release` for another target, a `release` folder for a
/// single file.
fn release_paths(unit: &mut project::Unit) {
    let exe = unit.executable.file_name().map(PathBuf::from).unwrap_or_default();
    let crossed =
        unit.out_dir.ends_with("dev") && unit.out_dir.ancestors().nth(2).is_some_and(|above| above.ends_with("target"));
    if unit.out_dir.ends_with("target/dev") || crossed {
        unit.out_dir = unit.out_dir.with_file_name("release");
        unit.executable = unit.out_dir.join(exe);
    } else {
        unit.out_dir = unit.out_dir.join("release");
        let dir = unit.executable.parent().map(Path::to_path_buf).unwrap_or_default();
        unit.executable = dir.join("release").join(exe);
    }
}

/// The libraries to link: the unit's C libraries and the Python
/// interpreter when the program uses it (chapter 15.3).
fn link_libs(unit: &project::Unit, cpu: Option<&str>) -> Result<Vec<String>, Failure> {
    let mut libs = unit.c_libs.link.clone();
    // The kernels of `@Fused` functions (27.6).
    libs.splice(0..0, fused::objects(unit, cpu)?);
    // An extension module is loaded by Python, which has the interpreter.
    if python::used(unit) && unit.python_module.is_none() {
        match &unit.python_home {
            Some(p) => libs.extend(python::pinned_link_flags(p)),
            None => libs.extend(python::link_flags()?),
        }
    }
    Ok(libs)
}

/// Why a program does not link for a microcontroller: for each function of
/// the project that needs a part of the runtime the chip has not, the way
/// to it, and otherwise what the linker said.
fn not_on_a_chip(unit: &project::Unit, program: &dovy_mir::Program, e: board::Unlinked) -> Failure {
    let reach = dovy_mir::reach::reach(program);
    let paths: Vec<_> = e.missing.iter().map(|s| (reach.path_to(s), format!("`{s}` of the runtime"))).collect();
    let explained = paths.iter().all(|(path, _)| path.is_some());
    let lacking = paths.into_iter().filter_map(|(path, what)| Some((path?, what))).collect();
    let sources: Vec<diag::Source<'_>> =
        unit.files.iter().map(|f| diag::Source { path: &f.display, text: &f.text }).collect();
    if chip_lacks(unit, program, &sources, lacking) && explained { Failure::Reported } else { e.message.into() }
}

/// Say of each function of the project that needs something a
/// microcontroller has not, at the end of a path from an entry point, that
/// it does. Whether there was one.
fn chip_lacks(
    unit: &project::Unit,
    program: &dovy_mir::Program,
    sources: &[diag::Source<'_>],
    lacking: Vec<(Vec<dovy_mir::FuncId>, String)>,
) -> bool {
    let own = |f: &dovy_mir::FuncId| {
        let loc = program.functions[f.0 as usize].loc;
        let display = &program.files.get(loc.file as usize)?.display;
        let source = sources.iter().find(|s| s.path == *display && !s.path.starts_with('<'))?;
        (loc.line > 0).then_some((source, loc))
    };
    let mut told = std::collections::HashSet::new();
    for (path, what) in lacking {
        let Some(at) = path.iter().rposition(|f| own(f).is_some()) else { continue };
        let (source, loc) = own(&path[at]).expect("a function of the project");
        if !told.insert((loc, what.clone())) {
            continue;
        }
        let mut names: Vec<&str> = path[at..].iter().map(|f| program.functions[f.0 as usize].name.as_str()).collect();
        names.dedup();
        let start = offset_of(source.text, loc.line as usize, loc.col as usize);
        let short = names[0].rsplit('.').next().unwrap_or(names[0]);
        let named = source.text.get(start..start + short.len()) == Some(short);
        let end = if named { start + short.len() } else { start };
        eprint!(
            "{}",
            diag::render(&diag::Diagnostic {
                source,
                range: dovy_syntax::TextRange::new((start as u32).into(), (end as u32).into()),
                message: &format!(
                    "`{}` needs {what}, which a microcontroller does not have: {}",
                    names[0],
                    names.join(" → ")
                ),
                help: Some("keep this code out of the chip's program, with `@When(os != \"none\")` on the function"),
            })
        );
    }
    if told.is_empty() {
        return false;
    }
    let errors = told.len();
    eprintln!("error: could not compile `{}`: {errors} error{}", unit.name, if errors == 1 { "" } else { "s" });
    true
}

/// Generate code for `program` and link it into `exe`.
fn emit(
    unit: &project::Unit,
    program: &dovy_mir::Program,
    exe: &Path,
    release: bool,
    extra: &Extra,
) -> Result<(), Failure> {
    let (obj_path, runtime, _held) = timings::time("codegen", || emit_object(unit, program, release, extra))?;
    if let Some(dir) = exe.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    if targets::wasi(targets::current()) {
        return Ok(timings::time("link", || web::link_wasi(&obj_path, &runtime, exe, program, release))?);
    }
    if targets::board(targets::current()) {
        return timings::time("link", || board::link(&obj_path, &runtime, exe, release))
            .map_err(|e| not_on_a_chip(unit, program, e));
    }
    if targets::web(targets::current()) {
        return Ok(timings::time("link", || web::link(&obj_path, &runtime, exe, &unit.name, program, release))?);
    }
    let recording = matches!(extra.profile, dovy_codegen::Profile::Record(_));
    let mut libs = link_libs(unit, extra.cpu.as_deref().filter(|_| release))?;
    // A hot program (30.8) gives the patches it loads its symbols.
    if !release && hot::applies(unit) {
        libs.push(hot::exporting(&obj_path, &runtime)?);
    }
    timings::time("link", || link::link(&obj_path, &[], &runtime, exe, targets::current(), &libs, recording))
        .map_err(|e| format!("{}{}", e.trim_end(), unit.c_libs.hints(None)))?;
    // `[build] embed-sbom`: the bill is made from the program as linked,
    // then linked again with the bill in a section of its own.
    if unit.embed_sbom && !recording {
        let bill = sbom::embedded(unit, program, exe, &sbom_options(release, extra.cpu.as_deref(), None))?;
        let section = sbom::section_object(&bill, &obj_path)?;
        timings::time("link", || {
            link::link(&obj_path, &[section.as_path()], &runtime, exe, targets::current(), &libs, recording)
        })
        .map_err(|e| format!("{}{}", e.trim_end(), unit.c_libs.hints(None)))?;
    }
    Ok(())
}

fn sbom_options<'a>(release: bool, cpu: Option<&'a str>, pgo: Option<&'a str>) -> sbom::Options<'a> {
    sbom::Options { release, target: targets::current(), cpu, pgo }
}

/// Generate code for `program` into the build directory, beside the
/// runtime library: the paths of the object and of the runtime.
/// Dev builds go through Cranelift, release builds through LLVM
/// (chapter 21.8). A dev build is mixed when some functions ask for the
/// release backend: `@Optimize` ones, and with `[profile.dev] deps =
/// "release"` those of dependencies and the standard library. LLVM then
/// compiles those, Cranelift the rest, and the two objects are combined
/// into one. With `explain`, LLVM writes there what it did to the code it
/// compiled; when it compiled none, the report says how to get one.
/// With the paths comes the lock of the objects, to be held until they
/// are linked.
fn emit_object(
    unit: &project::Unit,
    program: &dovy_mir::Program,
    release: bool,
    extra: &Extra,
) -> Result<(PathBuf, PathBuf, Option<std::fs::File>), Failure> {
    let explain = extra.explain.as_deref();
    use dovy_codegen::Backend;
    std::fs::create_dir_all(&unit.out_dir).map_err(|e| format!("cannot create {}: {e}", unit.out_dir.display()))?;
    if let Some(dir) = explain.and_then(Path::parent).filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let target = targets::current();
    let windows = target.contains("windows");
    let obj_path = unit.out_dir.join(format!("{}.{}", unit.name, if targets::msvc(target) { "obj" } else { "o" }));
    // Taken once the code is made, before the first object is written.
    let lock = || {
        let held = cachelock::objects(&unit.out_dir, &unit.name);
        link::whole(&obj_path);
        held
    };
    let held;
    let mut options = dovy_codegen::Options::new(&unit.name);
    options.target = targets::cross().then(targets::current_parsed);
    // Dev builds keep each function's machine code between builds
    // (`object(instance)`, chapter 21.3); `DOVY_CACHE=0` turns that off.
    if std::env::var_os("DOVY_CACHE").is_none_or(|v| v != "0") {
        options.cache = Some(cache_dir(unit).join("cache"));
    }
    // A watch's dev build is hot (30.8): whole, by Cranelift, with every
    // function exported for the patches built after it.
    let web = targets::small(target);
    let hot = !release && !web && hot::applies(unit);
    if hot {
        options.hot = dovy_codegen::Hot::Exports;
    }
    let optimized = if release || hot || web { Vec::new() } else { optimized_functions(unit, program) };
    if !optimized.is_empty() && !windows && dovy_codegen_llvm::find_clang().is_ok() {
        let mut fast = vec![false; program.functions.len()];
        for f in &optimized {
            fast[*f] = true;
        }
        let rest: Vec<bool> = fast.iter().map(|f| !f).collect();
        options.part = Some(dovy_codegen::Part { index: 0, count: 2, functions: rest, all_release: false });
        let mut llvm = dovy_codegen::Options::new(&unit.name);
        llvm.target = options.target.clone();
        llvm.opt = dovy_codegen::OptLevel::Release;
        llvm.part = Some(dovy_codegen::Part { index: 1, count: 2, functions: fast, all_release: false });
        llvm.explain = explain.map(Path::to_path_buf);
        llvm.cpu = extra.cpu.clone();
        // The two parts are compiled at once, the larger job (LLVM's)
        // started first: the build takes the longer of the two, not both.
        let (first, second) = std::thread::scope(|scope| {
            let optimized = scope.spawn(|| dovy_codegen_llvm::Llvm.compile(program, &llvm));
            let first = dovy_codegen_cranelift::Cranelift.compile(program, &options);
            (first, optimized.join().expect("a code generation thread panicked"))
        });
        let first = first.map_err(|e| format!("code generation failed: {e}"))?;
        let second = second.map_err(|e| format!("code generation failed: {e}"))?;
        let (a, b) =
            (unit.out_dir.join(format!("{}.dev.o", unit.name)), unit.out_dir.join(format!("{}.opt.o", unit.name)));
        held = lock();
        write(&a, &first)?;
        write(&b, &second)?;
        link::combine(&[&a, &b], &obj_path)?;
    } else if let Some(parts) = (release && !web).then(|| release_parts(program, extra)).flatten() {
        let count = parts.len();
        let objects = std::thread::scope(|scope| {
            let handles: Vec<_> = parts
                .into_iter()
                .enumerate()
                .map(|(index, functions)| {
                    let mut o = dovy_codegen::Options::new(&unit.name);
                    o.target = options.target.clone();
                    o.opt = dovy_codegen::OptLevel::Release;
                    o.cpu = extra.cpu.clone();
                    o.profile = extra.profile.clone();
                    o.part = Some(dovy_codegen::Part { index, count, functions, all_release: true });
                    scope.spawn(move || dovy_codegen_llvm::Llvm.compile(program, &o))
                })
                .collect();
            handles.into_iter().map(|h| h.join().expect("a code generation thread panicked")).collect::<Vec<_>>()
        });
        held = lock();
        let mut paths = Vec::new();
        for (i, object) in objects.into_iter().enumerate() {
            let object = object.map_err(|e| format!("code generation failed: {e}"))?;
            let path = unit.out_dir.join(format!("{}.{i}.o", unit.name));
            write(&path, &object)?;
            paths.push(path);
        }
        let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        link::combine(&refs, &obj_path)?;
    } else {
        let backend: &dyn Backend = if release {
            options.opt = dovy_codegen::OptLevel::Release;
            options.cache = None;
            options.explain = explain.map(Path::to_path_buf);
            options.profile = extra.profile.clone();
            options.cpu = extra.cpu.clone();
            &dovy_codegen_llvm::Llvm
        } else if web {
            // Only LLVM writes code for 32-bit addresses, in both build
            // modes (21.8).
            options.cache = None;
            &dovy_codegen_llvm::Llvm
        } else {
            if let Some(path) = explain {
                let note = format!(
                    "The dev build of `{}` compiled nothing with LLVM, so there is nothing to explain.\n\
                     Build with --release, or mark the functions to optimize @Optimize (chapter 21.8).\n",
                    unit.name
                );
                write(path, note.as_bytes())?;
            }
            &dovy_codegen_cranelift::Cranelift
        };
        let object = backend.compile(program, &options).map_err(|e| format!("code generation failed: {e}"))?;
        held = lock();
        write(&obj_path, &object)?;
        if hot {
            hot::after_build(unit, program)?;
        }
    }
    // Programs using `crypto` or `net.tls` get the runtime with AWS-LC, in a
    // file of its own: programs built in the same directory may differ.
    // A page's runtime answers that they are not supported.
    let crypto = !web
        && unit.files.iter().any(|f| {
            ["std.crypto", "std.net.tls"].iter().any(|p| f.package == *p || f.package.starts_with(&format!("{p}.")))
        });
    let flavour = if crypto { "dovy_runtime_crypto" } else { "dovy_runtime" };
    let runtime =
        unit.out_dir.join(if targets::msvc(target) { format!("{flavour}.lib") } else { format!("lib{flavour}.a") });
    let bytes = if crypto { targets::crypto_runtime(target)? } else { targets::runtime(target)? };
    write_if_changed(&runtime, bytes)?;
    Ok((obj_path, runtime, held))
}

/// How a release build splits its functions between objects compiled at
/// once, one per core (chapter 21.8): `None` to compile it whole, which
/// small programs, `--explain`, `@Hot` and profiles keep. `DOVY_UNITS`
/// sets the most parts; 1 turns splitting off.
fn release_parts(program: &dovy_mir::Program, extra: &Extra) -> Option<Vec<Vec<bool>>> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let most = std::env::var("DOVY_UNITS").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(cores.min(8));
    if most < 2 || extra.explain.is_some() || !matches!(extra.profile, dovy_codegen::Profile::None) {
        return None;
    }
    if program.functions.iter().any(|f| f.hot) {
        return None;
    }
    let size = |f: &dovy_mir::Function| f.blocks.iter().map(|b| b.stmts.len() + 1).sum::<usize>();
    let total: usize = program.functions.iter().map(size).sum();
    // Below this a whole build takes well under a second.
    let threshold = std::env::var("DOVY_UNIT_MIN").ok().and_then(|v| v.parse().ok()).unwrap_or(1_500);
    if std::env::var_os("DOVY_UNIT_DEBUG").is_some() {
        eprintln!("release parts: {total} statements");
    }
    if total < threshold {
        return None;
    }
    let count = most.min(total / (threshold / 2)).max(2);
    Some(split_functions(program, count))
}

/// The functions of each of `count` parts: as they are laid out
/// (`dovy_mir::reach::layout`), cut where each part has its share of the
/// statements, so that what runs together lies together. The compiler
/// written in Dovy splits them the same way
/// (`src/compiler/src/codegen/parts.dovy`).
fn split_functions(program: &dovy_mir::Program, count: usize) -> Vec<Vec<bool>> {
    let size = |f: &dovy_mir::Function| f.blocks.iter().map(|b| b.stmts.len() + 1).sum::<usize>();
    let total = program.functions.iter().map(size).sum::<usize>().max(1);
    let mut parts = vec![vec![false; program.functions.len()]; count];
    let mut before = 0;
    for i in dovy_mir::reach::layout(program) {
        parts[(before * count / total).min(count - 1)][i] = true;
        before += size(&program.functions[i]);
    }
    parts
}

/// The functions a dev build compiles with LLVM: `@Optimize` ones (and
/// their lambdas), and with `[profile.dev] deps = "release"` those whose
/// code is in a dependency or the standard library. Glue for the runtime
/// stays with Cranelift. `DOVY_MIXED=0` turns mixed builds off, and
/// `DOVY_MIXED=deps` acts as `deps = "release"` (for the test suite).
fn optimized_functions(unit: &project::Unit, program: &dovy_mir::Program) -> Vec<usize> {
    let mixed = std::env::var("DOVY_MIXED").unwrap_or_default();
    if mixed == "0" {
        return Vec::new();
    }
    let release_deps = unit.release_deps || mixed == "deps";
    let library = |file: u32| {
        let file = file as usize;
        file >= unit.files.len() || unit.file_scope.get(file).is_some_and(|s| *s != 0)
    };
    program
        .functions
        .iter()
        .enumerate()
        .filter(|(_, f)| f.abi == dovy_mir::Abi::Dovy && (f.optimize || (release_deps && library(f.loc.file))))
        .map(|(i, _)| i)
        .collect()
}

/// Where `dovy run` builds a single file: a directory of this process, so
/// that runs side by side (of one program in two modes, say) never write
/// each other's objects. `dovy run` removes it when the program ends.
pub(crate) fn run_dir() -> PathBuf {
    std::env::temp_dir().join("dovy-run").join(std::process::id().to_string())
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    link::replacing(path, || std::fs::write(path, bytes)).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Write `bytes` unless the file already holds them. The new file is
/// written beside it and renamed over it, so a linker in another `dovy`
/// reading the old one never sees half of the new one.
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    write(&tmp, bytes)?;
    link::replacing(path, || std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("cannot write {}: {e}", path.display())
    })
}

/// The program that starts the one `dovy run` built for a microcontroller,
/// with its arguments.
static STARTED_BY: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// The identity of the build `dovy run` or `dovy replay` just made
/// ([`fingerprint::identity`]).
pub(crate) static BUILD_IDENTITY: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn run(exe: &Path, args: &[String]) -> Result<ExitCode, Failure> {
    run_with(exe, args, &[])
}

/// Run the program with `more` added to its environment.
pub(crate) fn run_with(exe: &Path, args: &[String], more: &[(&str, String)]) -> Result<ExitCode, Failure> {
    Ok(ExitCode::from(run_status(exe, args, more)? as u8))
}

/// Run the program with `more` added to its environment: its exit
/// status. When a signal ended it, that is said, and the status is 128 and
/// the signal's number, as a shell gives it.
pub(crate) fn run_status(exe: &Path, args: &[String], more: &[(&str, String)]) -> Result<i32, Failure> {
    let mut command = match STARTED_BY.get().and_then(|words| words.split_first()) {
        Some((program, words)) => {
            if !args.is_empty() {
                return Err("a program on a microcontroller takes no arguments".to_string().into());
            }
            let mut c = std::process::Command::new(program);
            c.args(words).arg(exe);
            c
        }
        None => std::process::Command::new(exe),
    };
    // The program's configuration reads the profiles the build was for
    // (24.3): `--profile`, `DOVY_PROFILE`, the manifest's, else `dev`.
    command.env("DOVY_PROFILE", dovy_hir::inject::profile().unwrap_or_else(|| "dev".into()));
    command.envs(more.iter().map(|(k, v)| (k, v)));
    let status = command.args(args).status().map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    if let Some(n) = signal_of(status) {
        eprintln!("error: the program was stopped by {}", signal_name(n));
        return Ok(128 + n);
    }
    Ok(status.code().unwrap_or(1))
}

/// The signal that ended a program, when one did.
pub(crate) fn signal_of(status: std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    return std::os::unix::process::ExitStatusExt::signal(&status);
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

/// The signal `n` as a message names it: `SIGSEGV (segmentation fault)`.
pub(crate) fn signal_name(n: i32) -> String {
    let (name, what) = match (n, cfg!(target_os = "macos")) {
        (1, _) => ("SIGHUP", "its terminal closed"),
        (2, _) => ("SIGINT", "interrupted"),
        (3, _) => ("SIGQUIT", "asked to quit"),
        (4, _) => ("SIGILL", "illegal instruction"),
        (5, _) => ("SIGTRAP", "breakpoint"),
        (6, _) => ("SIGABRT", "aborted"),
        (7, false) | (10, true) => ("SIGBUS", "bus error"),
        (8, _) => ("SIGFPE", "arithmetic error"),
        (9, _) => ("SIGKILL", "killed"),
        (11, _) => ("SIGSEGV", "segmentation fault"),
        (13, _) => ("SIGPIPE", "its output was closed"),
        (15, _) => ("SIGTERM", "asked to end"),
        (24, _) => ("SIGXCPU", "out of processor time"),
        _ => return format!("signal {n}"),
    };
    format!("{name} ({what})")
}

/// `dovy interpret`: run the program's MIR, unoptimized, in the
/// reference interpreter.
fn interpret(path: Option<&Path>, args: &[String]) -> Result<ExitCode, Failure> {
    // Fibers change hands only at polls there: every turn keeps its own.
    dovy_mir::opt::poll_every_turn();
    use std::io::Write;
    let (unit, program) = frontend(path, &std::env::temp_dir())?;
    let mut all = vec![unit.name.clone()];
    all.extend(args.iter().cloned());
    let options = dovy_interp::Options {
        args: &all,
        stdin: dovy_interp::Input::Process,
        steps: u64::MAX,
        check_leaks: std::env::var_os("DOVY_CHECK_LEAKS").is_some(),
        schedule_seed: std::env::var("DOVY_SCHEDULE_SEED").ok().and_then(|s| s.parse().ok()),
        script: None,
    };
    let outcome = dovy_interp::run(&program, &options).map_err(|e| format!("interpreter: {e}"))?;
    let _ = std::io::stdout().write_all(&outcome.stdout);
    let _ = std::io::stderr().write_all(&outcome.stderr);
    Ok(ExitCode::from(outcome.status as u8))
}

fn parse_tree(file: &Path) -> Result<ExitCode, Failure> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let parse = dovy_syntax::parse(&text);
    print!("{}", parse.debug_tree());
    Ok(if parse.errors().is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) })
}
