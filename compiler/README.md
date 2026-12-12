# The Dovy compiler, written in Dovy

This is Phase 5 of the [roadmap](../spec/roadmap.md): the compiler rewritten in Dovy, in place of the one written in Rust under `crates/`. It is meant to compile itself and to build programs faster than the Rust-written compiler.

It grows stage by stage. The Rust compiler builds it until it can build itself, and each stage must give the output of the same stage of the Rust compiler before the next one starts.

## What is here

| Stage | Where | State |
|---|---|---|
| Lexer, parser and syntax tree | `src/syntax` | Done: the same trees and errors as `dovy_syntax` |
| Names, types and compile-time evaluation | | Next |
| MIR, ownership passes and the verifier | | |
| Code generation | | |
| Driver and tools | | |
| The compiler compiling itself | | |

`src/syntax` holds the kinds of tokens and nodes (`kinds.dovy`, written by `tools/kinds.py` from the Rust kinds), the lexer (`lexer.dovy`, with the Unicode tables of `letters.dovy`), the parser machinery (`parser.dovy`), the grammar (`grammar.dovy`, `items.dovy`, `exprs.dovy`, `types.dovy`, `patterns.dovy`) and the tree (`tree.dovy`).

## Building and running

```text
dovy build compiler -o dovyc
./dovyc parse file.dovy
```

`dovyc parse` prints the syntax tree and the syntax errors of a file, in the form `dovy parse` prints them.

## How it is checked

The test `selfhost` of `crates/dovy_cli` builds this compiler and compares its trees with those of the Rust parser on every Dovy file of the repository, on 1,500 damaged copies of them, and on the limits of nesting, chain length and error count. Two tools do the same by hand on any directory:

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
