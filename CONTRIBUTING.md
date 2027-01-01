# Working on Dovy

The compiler is written in Rust ([chapter 21](spec/21-implementation.md)). You need a recent stable Rust toolchain and the platform's linker: the Xcode command line tools on macOS, a C toolchain on Linux, or Visual Studio Build Tools on Windows.

```bash
cargo build                     # builds the `dovy` tool at target/debug/dovy
cargo test --workspace          # unit tests, the spec-example corpus and end-to-end builds
target/debug/dovy new hello && cd hello && ../target/debug/dovy run
```

The repository is split into modules: `core` (the crates and `src/std/`) and the Dovy projects built on it (`products/db/`, `products/ui/`, `ai/`, `src/packages/`), each built only when named (`./build.sh db`, `./build.sh --list`). `core` never depends on another module, and a module depends only on `core` and the modules it declares; see [Building by module](docs/03-building-by-module.md). `DOVY_MODULES=core cargo test --workspace` skips the modules' tests.

## Layout

| Crate | What it does |
|---|---|
| `src/compiler-rs/dovy_syntax` | Lexer (`logos` plus hand-written string interpolation), recursive-descent parser for the whole grammar of [chapter 22](spec/22-grammar.md), lossless `rowan` tree, typed AST views |
| `src/compiler-rs/dovy_hir` | Name resolution and type checking: signatures first, then each body on its own ([chapter 21.3](spec/21-implementation.md)) |
| `src/compiler-rs/dovy_mir` | MIR (typed locals, places, basic blocks, explicit checks), and the lowering from HIR |
| `src/compiler-rs/dovy_codegen_cranelift` | The dev backend: MIR to a native object file |
| `src/compiler-rs/dovy_runtime` | The runtime linked into every program. Freestanding (`no_std`, abort on panic), so it has its own Cargo workspace; `dovy_cli`'s build script builds it and embeds it in the tool |
| `src/compiler-rs/dovy_cli` | The `dovy` command: `new`, `build`, `run`, `check`, `dap` |

## Pipeline today

`dovy build` parses every `.dovy` file of `src/`, type-checks the package into HIR, lowers it to MIR, compiles it with Cranelift, writes the embedded runtime next to the object file, and links both with the platform linker into `target/dev/<name>`. A single file works too: `dovy run script.dovy`.

The compiler covers primitives, strings with interpolation, functions (default and named arguments, inferred result types for expression bodies), `const`, values, classes, properties, `init` blocks, static functions, `if`, `while`, `for` over integer ranges, and the checks of chapter 2 (overflow, division by zero, lossy conversions). Anything else is reported as not compiled yet, at its exact location, rather than miscompiled.

The checker is written as plain functions over the package; they become cached queries (salsa) when the language server needs incremental re-checking in Phase 2, without changing their shape.

Calling convention between Dovy functions: scalars are machine values; a value or string argument is passed as the address of the caller's copy, which the callee copies on entry; a value or string result is written through a hidden first parameter; `self` of a `mut fun` is the address of the caller's variable. A class instance is a pointer to a 16-byte header (reference count, type descriptor) followed by its fields. Nothing is freed until reference counting arrives (roadmap Phase 1, step 4).

Debugging (chapter 20): every MIR statement and terminator carries its source position, which becomes a Cranelift source location and a DWARF line row. Dev builds are unoptimized, keep frame pointers, and keep each variable of the source in its own stack slot, so DWARF describes it as one frame-pointer offset for the whole function (`dovy_codegen_cranelift/src/debug.rs`). macOS and Linux get DWARF 4. Windows objects get CodeView (`.debug$S` symbols and C13 line tables, `.debug$T` types; `codeview.rs`), which `link.exe /DEBUG` turns into a PDB beside the program. `llvm-readobj --codeview` and `lld-link` with `llvm-pdbutil` check it on any host. A failing check calls the runtime with its frame pointer and its function's index; the runtime walks the frame-pointer chain and names each return address through `dovy_trace_table`, which the compiler emits (`trace.rs` documents its layout). `dovy dap` builds the program a `launch` request names and passes the session to LLVM's `lldb-dap` (`DOVY_LLDB_DAP` overrides where it is found); `tests/debugger.rs` drives it and is skipped where `lldb-dap` is missing.

Hidden debugging commands: `dovy parse <file>` prints the syntax tree, `dovy mir [path]` prints the MIR.

## Conventions

- Arguments narrower than 32 bits to runtime functions are zero-extended, as the C calling convention requires.
- Symbols of Dovy functions are `_DV` followed by each package path component and the name, each prefixed by its length in bytes: `fun main` in package `hello` is `_DV5hello4main`. The runtime calls `dovy_entry`, which the compiler emits to run `fun main`; runtime functions are `dovy_rt_*`.
- `tests/conformance` holds programs with their expected output or diagnostics; see its README. Every compiler change keeps it green on every CI target, and new behaviour comes with a program there.
- Every Dovy example in the specification must parse (`spec_examples` test). When the parser and the grammar disagree, fix whichever is wrong and record it in the [decision log](spec/decisions.md).
- `cargo fmt` and `cargo clippy --workspace --all-targets` are clean; CI denies warnings.

Every source file (`.rs`, `.dovy`, `.toml`, `.yml`) starts with the copyright and licence header, in the file's comment style:

```
// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0
```

The `headers` test (`cargo test --test headers`) fails on a file without it, so CI catches a new file that misses it.

## Licence of contributions

Every commit carries a Developer Certificate of Origin sign-off (`git commit -s`). There is no copyright assignment.

- **Code** (everything outside `SPEC.md`, `spec/` and `docs/`) is contributed under the MIT License or the Apache License 2.0, at the user's choice, like the rest of the code.
- **Specification and documentation text** (`SPEC.md`, `spec/`, `docs/`) is contributed under [CC BY-NC-ND 4.0](LICENSE-DOCS). By submitting it, you also grant the copyright holder, Nassim MOUALEK, a perpetual, worldwide, non-exclusive, royalty-free licence to use, modify and sublicense your contribution under other terms, including the [commercial licence](COMMERCIAL-LICENSE.md). You keep your copyright and may use your own text as you wish.
