# Working on Dovy

The compiler is written in Rust ([chapter 21](spec/21-implementation.md)). You need a recent stable Rust toolchain and the platform's linker: the Xcode command line tools on macOS, a C toolchain on Linux, or Visual Studio Build Tools on Windows.

```bash
cargo build                     # builds the `dovy` tool at target/debug/dovy
cargo test --workspace          # unit tests, the spec-example corpus and end-to-end builds
target/debug/dovy new hello && cd hello && ../target/debug/dovy run
```

## Layout

| Crate | What it does |
|---|---|
| `crates/dovy_syntax` | Lexer (`logos` plus hand-written string interpolation), recursive-descent parser for the whole grammar of [chapter 22](spec/22-grammar.md), lossless `rowan` tree, typed AST views |
| `crates/dovy_mir` | MIR, and the lowering from syntax to MIR |
| `crates/dovy_codegen_cranelift` | The dev backend: MIR to a native object file |
| `crates/dovy_runtime` | The runtime linked into every program. Freestanding (`no_std`, abort on panic), so it has its own Cargo workspace; `dovy_cli`'s build script builds it and embeds it in the tool |
| `crates/dovy_cli` | The `dovy` command: `new`, `build`, `run`, `check` |

## Pipeline today

`dovy build` parses every `.dovy` file of `src/`, lowers the package to MIR, compiles it with Cranelift, writes the embedded runtime next to the object file, and links both with the platform linker into `target/dev/<name>`. A single file works too: `dovy run script.dovy`.

Until the type checker exists, lowering accepts functions without parameters or results, calls between them, and `print` of a string literal (escapes, Unicode and `"""` strings included). Anything else is reported as not compiled yet, at its exact location, rather than miscompiled.

Hidden debugging commands: `dovy parse <file>` prints the syntax tree, `dovy mir [path]` prints the MIR.

## Conventions

- Symbols of Dovy functions are `_DV` followed by each package path component and the name, each prefixed by its length in bytes: `fun main` in package `hello` is `_DV5hello4main`. The runtime calls `dovy_entry`, which the compiler emits to run `fun main`; runtime functions are `dovy_rt_*`.
- Every Dovy example in the specification must parse (`spec_examples` test). When the parser and the grammar disagree, fix whichever is wrong and record it in the [decision log](spec/decisions.md).
- `cargo fmt` and `cargo clippy --workspace --all-targets` are clean; CI denies warnings.
