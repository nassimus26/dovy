# Roadmap

[Back to the index](../SPEC.md)

These estimates are made with the whole specification in view, including the built-in conveniences of chapter 24, the native standard library of chapter 17, every tier-1 target and the migration tools. They are estimates, not commitments.

## Assumptions

- **Effort is in months of full-time work.** Part-time work stretches the calendar accordingly.
- **Two team shapes are estimated:**
  - **Solo**: one experienced developer working full-time with Claude.
  - **Team**: four engineers working with Claude, one each on the compiler, the runtime, the standard library and tools, and migration.
- **Working with Claude** speeds up writing code, tests and documentation substantially. It speeds up design, debugging of the backends and runtime, and performance work much less, and those dominate a compiler's schedule. The estimates assume a gain of about 1.5x over working without it, not more.
- The ranges cover normal surprises. They do not cover a change of scope.

## Phases

| Phase | Solo | Team | Deliverable | Done when |
|---|---|---|---|---|
| 0. Foundation | 1 month | 2 weeks | Specification locked (Draft 0.3, done); repository, continuous integration on macOS, Linux and Windows; lexer and parser for the whole grammar; "hello world" through Cranelift | A native binary produced by `dovy build` prints a line on all three operating systems |
| 1. Core language | 10 to 14 months | 5 to 7 months | Type checker for the whole language, Cranelift backend, reference counting with its optimizations, fibers and the scheduler, debugger, packages, `dovy test`, formatter, C interop | The conformance suite for chapters 1 to 13 and 25 passes on every native tier-1 target, and a program can be stepped through in an editor |
| 2. Services | 6 to 9 months | 3 to 4 months | LLVM backend and release builds; standard library for services (chapter 17); built-in conveniences (chapter 24); Python interop; language server | The web service of the tour runs from one binary, starts in under 10 ms, and passes its tests in both build modes |
| 3. Migration demo | 6 to 9 months | 3 to 4 months | `dovy migrate` for one source language on a real web service of 20,000 to 50,000 lines, with its framework mapped | The migrated service passes its original tests, and a benchmark of memory, startup and throughput against the original is published |
| 4. Usable 0.x | 16 to 22 months | 8 to 11 months | WebAssembly targets (`wasm32-wasi`, `wasm32-web`); package registry; migration from the second source language; Rust and Java interop; native tensors; stable APIs; security review of the runtime and of `crypto` | Outside teams ship services on it, and the same package builds for every tier-1 target |
| 5. 1.0 | 10 to 14 months | 5 to 7 months | Migration from the third source language; C++ bindings; mobile library targets; complete conformance suite; documentation and a book; long-term-support release | The stability guarantee of chapter 26 begins |

| Milestone | Solo | Team |
|---|---|---|
| First native binary | 1 month | 2 weeks |
| A real web service on Dovy | about 1.5 to 2 years | about 9 to 12 months |
| Public migration demo | about 2 to 2.75 years | about 1 to 1.5 years |
| 1.0 | about 4 to 5.75 years | about 2 to 3 years |

For comparison, the languages that reached a stable release in this space each took several years with teams larger than four. The solo estimate is realistic only because the scope is fixed by this specification and the work is ordered so that each phase ends in something usable.

WebAssembly constrains the design from Phase 1: every feature is checked against what WebAssembly can express, even though the target is built in Phase 4.

## Phase 1 in order

Each step ends with conformance tests that run in both build modes once the second backend exists.

1. Type checker for primitives, functions, values and classes; Cranelift backend; `dovy run`.
2. Debug information and the debug adapter. Everything after this step is debuggable as it is written.
3. Enums, `match`, nullable types, `Result`, generics, traits.
4. Reference counting with its optimizations; strings and collections; cycle handling.
5. Runtime: fibers, scheduler, I/O, `async`/`await`, channels, `shared class`.
6. Packages, imports, the manifest, `dovy test`, `dovy fmt`.
7. Annotations, compile-time evaluation and reflection; `@Derive`, `@Data`, `@Builder`.
8. C interop.

## Phase 2 in order

1. LLVM backend and release builds; differential testing against Cranelift.
2. Native standard library core: Unicode, regex, numbers, date and time, I/O, networking.
3. TLS over the audited cryptography library; HTTP/1.1 and HTTP/2, then HTTP/3.
4. Data formats, validation, configuration, dependency injection.
5. Controllers, typed clients, checked SQL, migrations, repositories.
6. Caching, scheduling, resilience, observability, events.
7. Python interop.
8. Language server.

## Main risks

| # | Risk | Mitigation |
|---|---|---|
| 1 | Cycles in shared, migrated object graphs ([Q5](open-questions.md)) may force a concurrent collector into the compatibility runtime | Measure on real projects in Phase 3 before designing it |
| 2 | Two backends that must agree; every difference is a bug users will hit | One MIR, all semantics decided before code generation, the conformance suite in both modes, differential testing and fuzzing |
| 3 | Migration fidelity for frameworks built on runtime reflection | Interop first, then mapped frameworks, one at a time |
| 4 | The per-object lock of `shared class` allows deadlock ([Q4](open-questions.md)) | Deadlock detection in the runtime and the test scheduler; lock-free types in `sync` |
| 5 | Scope: the full feature list is several years of work | Each phase ends in something that can be shown; later phases are cut before earlier ones are diluted |
| 6 | Performance claims not holding | Publish benchmarks from Phase 2 onward against the main compiled, virtual-machine and interpreted alternatives, including the unfavourable results |
| 7 | An existing, well-funded language in the same space | The differentiator is verified automatic migration; Phase 3 exists to prove it early |
| 8 | Chapter 24 and the native standard library are as large as the compiler | They are written in Dovy, so they also test the language; Phase 2 ships the minimum a service needs and the rest follows in Phase 4 |

## What is not scheduled

A native automatic-differentiation and GPU stack, shapes in tensor types, self-hosting and a browser-side UI framework are research or post-1.0 topics. They are described where relevant so the language does not close the door on them.
