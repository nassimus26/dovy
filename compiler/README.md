# The Dovy compiler, written in Dovy

This is Phase 3 of the [roadmap](../spec/roadmap.md): the compiler rewritten in Dovy, in place of the one written in Rust under `crates/`. It is meant to compile itself and to build programs faster than the Rust-written compiler.

It grows stage by stage. The Rust compiler builds it until it can build itself, and each stage must give the output of the same stage of the Rust compiler before the next one starts.

## What is here

| Stage | Where | State |
|---|---|---|
| Lexer, parser and syntax tree | `src/syntax` | Done: the same trees and errors as `dovy_syntax` |
| Names, types and compile-time evaluation | `src/types`, `src/hir`, `src/check` | Started: the table of types; the first pass over declarations, signatures and generated members, as `dovy_hir` collects them; 99.9% of the repository's function bodies checked as `dovy_hir` checks them, compile-time reflection, `dyn`, inheritance and remote calls included |
| MIR, ownership passes and the verifier | `src/mir` | Started: the MIR, read and written as text; retain and release pairs cancelled and unreached runtime components left out; the verifier, with its ownership proof, giving the reports of `dovy_mir` |
| Code generation | `src/codegen` | Started: the LLVM IR of the release backend and the objects clang makes of it with the trace table, the same byte for byte as `dovy_codegen_llvm` makes them, with each platform's C convention |
| Driver and tools | `src/driver`, `src/query` | Started: a project's unit loaded as `dovy` loads it, with its dependencies, lock file and standard packages; the incremental query engine and a session kept across edits |
| The compiler compiling itself | | |

`src/syntax` holds the kinds of tokens and nodes (`kinds.dovy`, written by `tools/kinds.py` from the Rust kinds), the lexer (`lexer.dovy`, with the Unicode tables of `letters.dovy`), the parser machinery (`parser.dovy`), the grammar (`grammar.dovy`, `items.dovy`, `exprs.dovy`, `types.dovy`, `patterns.dovy`) and the tree (`tree.dovy`).

`src/types` holds the types (`types.dovy`): a type is a kind and a number, and the types built from others (`T?`, `List<Int>`, `any Show`, function types) are made once in a table.

`src/hir` holds the checked program (`program.dovy`), the first pass over the declarations (`collect.dovy`), which follows `collect_with` of `crates/dovy_hir/src/collect.rs` phase by phase, the resolution of written types (`resolve.dovy`), the annotations written on declarations (`annotations.dovy`), dependency injection (`inject.dovy`), annotations that wrap functions or fill registries (`wrap.dovy`), and the declarations the compiler writes itself (`derive.dovy`: the builder of a `@Builder` type; `members.dovy`: derived members, written as Dovy text and parsed). Ported so far: the built-in `Result`; the traits and the types with their type parameters and the defaults of these; builders; written types (type arguments, `any Trait`, tuples, function types, `@Convention(C)`, sizes and `Simd<T, auto>`, C types); superclasses, the order that puts them before their subclasses and the `Name.parts` types; the fields of every type and the variants of every enum; the naming of `dyn`; the signatures of top-level functions, constants, annotations' defaults, `extend` blocks, extension properties, lazy values, a script's `main` and the program's entry; the members of traits; the methods, properties and constructor of each type, the traits it implements (a result taken from the trait, a field read through a trait) and what it replaces of its superclass, and `extend Type : Trait` blocks of declared and built-in types; the functions that fill a superclass's part of a subclass; annotations, each checked against its declaration, with a function per argument, and `@Derive`; the backing values of enums; the bounds of type parameters, written on them, in `where` clauses and by `some Trait`, with the traits each bound's trait extends; `wire<T>()` with `@Component`, `@Provides`, profiles, conditions, scopes, `with` and `wireClosing`; wrap annotations and compile-time registries; the class of each `@HttpClient` trait (`clients.dovy`) and of each `@Repository` trait, over SQL or MongoDB (`repos.dovy`), written into its file with the same text (`dovyc expanded`); the derivatives of `@Differentiable` functions, reverse and forward mode, and of `@Derivative(of = f)` (`diff.dovy`); the derived members (`__eq` and `hash`, `compare`, `default`, `builder`, `show`, an enum's `name`, `parse`, `all`, `raw`, `fromRaw`), whose text is compared too (`dovyc generated`), and `__dynCall`, the methods of a type reached by name from `dyn` (`dovyc signatures`: what `dovy signatures` prints, in full for every file). Packages and imports are ported too: `dovyc unit-signatures` collects a whole project, with its dependencies, as `dovy unit` writes it out. Function bodies are in `src/check` (below). Not yet: most of the first pass's messages (a problem is recorded where the Rust compiler reports one, but only some of the texts are the same).

`src/check` checks function bodies, following `crates/dovy_hir/src/check.rs` function by function: `body.dovy` holds what a checked body is (expressions, statements, patterns and locals, numbered as the Rust checker numbers them) and prints it as `dovy bodies` does; `checker.dovy` holds the checker (inference of generic arguments, coercions, narrowing, calls, members, extensions, lambdas, loops, enums, `?` and `??`, inferred results and fields, and which functions are templates checked only where they are expanded); `bounds.dovy` decides whether a type implements a trait and checks the bounds of generic calls; `tuple.dovy` checks tuples and `let` and `for` that take values apart; `maps.dovy` checks map literals and `?.`; `pattern.dovy` checks `match` and patterns, and `exhaust.dovy` decides exhaustiveness and reachability as `exhaust.rs` does. `src/hir/collected.dovy` gives it what the first pass found, with where each function's body is written. `dovyc bodies PRELUDE_DIR FILE` prints the bodies of a file's functions, with the errors found in them; a body that uses something not ported yet prints `unported` and what it is.

`src/driver` loads what to build, following `crates/dovy_cli/src/project.rs` and `crates/dovy_pkg`: `dovy.toml` (`manifest.dovy`), versions and requirements (`versions.dovy`), the lock file (`lock.dovy`), the dependency graph, with path dependencies resolved and Git and registry ones read from the lock file and the cache (`resolve.dovy`), the packages of `src/` and the unit itself (`project.dovy`), the standard library's packages pulled in by imports (`stdlib.dovy`), paths as text (`paths.dovy`), and the unit written out or collected (`unit.dovy`, `check.dovy`). `dovyc unit STD_DIR PROJECT OUT` writes what `dovy unit PROJECT OUT` writes, and `dovyc project-signatures STD_DIR PRELUDE_DIR PROJECT` collects the project whole; the `selfhost_unit` test compares both on every project of the repository and on fixtures for the other cases and errors. Not yet: fetching Git dependencies, and the bindings of `import c`, `openapi`, `proto` and `py`, which `dovyc` refuses with a message.

`src/query` holds the incremental query engine (`engine.dovy`): inputs set with a fingerprint, derived queries computed by the function of their kind while the engine records what they read, a revision per change, reuse once what was read is verified unchanged, and early cut-off when a query is computed again to the same fingerprint. `session.dovy` keeps a unit across edits, as `dovy lsp` will: `parse(file)`, `items(file)`, what the first pass reads of a file (`items.dovy`), and `signatures`, so a body edit stops at its file's items.

## Building and running

```text
dovy build compiler -o dovyc
./dovyc parse file.dovy
./dovyc declarations crates/dovy_hir/src file.dovy
```

`dovyc parse` prints the syntax tree and the syntax errors of a file, in the form `dovy parse` prints them. `dovyc declarations` prints the traits and types a file declares after the prelude's, each type with its superclass, fields and variants, in the form `dovy declarations` prints them; it reads the prelude from the directory given first, until this compiler carries its own.

## How it is checked

The test `selfhost` of `crates/dovy_cli` builds this compiler and compares its trees with those of the Rust parser on every Dovy file of the repository, on 1,500 damaged copies of them, and on the limits of nesting, chain length and error count. It then compares the declarations of both compilers on the same files (but those with `@HttpClient` or `@Repository`) and on 300 damaged copies, the checked bodies of every function (each body this compiler checks must be the same, the errors too where every body of a file is checked, and at least 94% of the bodies must be checked), and runs this compiler's own tests (`dovy test` in `compiler/`). Two tools do the same by hand on any directory:

```text
python3 compiler/tools/mutate.py --out /tmp/mutants --count 4000 --seed 1 tests std
python3 compiler/tools/compare.py --dovy target/release/dovy --dovyc ./dovyc tests std /tmp/mutants
```

## Measurements

On the development machine (Linux x64, 4 cores), 12 December 2026, with the lexer and parser only (4,300 lines of Dovy):

| What | Time |
|---|---|
| Dev build of this compiler by the Rust-written compiler | 0.5 s |
| Release build of this compiler by the Rust-written compiler | 10.7 s |
| Parsing and printing the tree of a 1 MB source, Dovy-written parser (release build) | 0.12 s |
| The same with the Rust-written parser | 0.15 s |

`src/mir` holds the MIR (`mir.dovy`, following `crates/dovy_mir/src/lib.rs`), its text form (`text.dovy`: `dovy mir-text FILE` writes a lowered program with nothing left out, and `dovyc mir` reads it and writes it back the same), the runtime functions with their signatures (`runtime.dovy`, written by `tools/runtime.py` from the Rust table), what a program reaches (`reach.dovy`), the passes run after lowering (`opt.dovy`: `moves` and `components`) and the verifier (`verify.dovy` for the contract check, `prove.dovy` for the ownership proof). Until lowering is written here, all of it runs on programs the Rust compiler lowers: `dovyc mir-optimized` on the program left untouched under `DOVY_MIR_RAW=1` must give the program the Rust compiler gives, and `dovyc mir-verify` must print the report of `dovy mir-verify`, on programs as they are and on programs `--mutant SEED` breaks on purpose; `crates/dovy_cli/tests/selfhost_mir.rs` checks them.

`src/codegen` holds the release backend as far as its text: the LLVM IR of a whole program (`llvm.dovy` for the module, its data, method tables, type information, declarations, inline reference-count helpers and entry points; `function.dovy` for each function, its checks, failures, calls and the C convention's struct passing; `cabi.dovy`, how System V, Windows and Arm64 pass `@Layout(C)` structs and C enums; `dot.dovy`, `dotAccumulate` on vectors). `parts.dovy` shares a release build's functions between parts, one per core, as the Rust driver does. `dovyc llvm-ir MIR_TEXT TRIPLE VNNI512 VNNI256 SDOT [PARTS]` writes the IR from the MIR text, whole or part by part, and must write what `dovy llvm-ir FILE [--target T] [--parts N]` writes; `crates/dovy_cli/tests/selfhost_llvm.rs` checks it on the host, for the programs that call C on Arm64 macOS and Linux and on Windows, and for the benchmarks split into parts. `asm.dovy` then runs `clang` on the text as the Rust backend does (through `os.run`) and adds the trace table the runtime prints stack traces from, which it reads back from the DWARF of the object clang wrote: `object.dovy` reads ELF, Mach-O and COFF objects with their relocations, and `dwarf.dovy` the line tables and inlined calls. `dovyc object MIR_TEXT TRIPLE VNNI512 VNNI256 SDOT OUT release|dev [PARTS]` must write the object `dovy llvm-ir FILE --object OUT [--release] [--parts N]` writes, byte for byte; the same test checks it.
