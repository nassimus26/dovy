# Dovy

Dovy is a statically typed, compiled, general-purpose programming language. It aims to read like the most concise scripting languages, run close to the speed of systems languages, ship as a single native binary or a WebAssembly module, and bring existing code bases with it.

**Author:** Nassim MOUALEK

> **Status:** specification, Draft 0.3. There is no compiler yet, and every performance figure below is a target, not a measurement.

## Why another new language?

Because today a team has to choose which half of a good language it wants.

- **Easy languages are slow or heavy.** Interpreted languages are pleasant to write and slow to run. Languages on a virtual machine run fast once warm, but they pay with start-up time, memory headroom, garbage-collection pauses and a runtime that must be installed next to the program.
- **Fast languages are hard.** Systems languages give native speed and predictable memory, but ask every developer to satisfy a borrow checker or manage memory by hand. Most application teams cannot afford that learning curve for business code.
- **Productivity lives in frameworks, not in the language.** Validation, configuration, dependency injection, serialization and HTTP endpoints usually come from large frameworks built on runtime reflection. They make startup slow, push errors from build time to run time, and stop programs from being compiled ahead of time.
- **Nobody rewrites a working system.** A new language is only adopted for new projects, because moving an existing code base means a manual rewrite that no business will pay for.

Dovy is designed to remove those trade-offs together:

| You usually choose between | Dovy gives you |
|---|---|
| Readable code or fast code | Concise syntax, compiled ahead of time to machine code, with no virtual machine and no JIT warm-up |
| Automatic memory or predictable memory | Reference counting optimized at compile time: no tracing collector, no pauses, no borrow checker |
| Safety or an escape hatch | No null dereferences, no data races, no use after free, checked arithmetic, with `unsafe` blocks for the lowest layers |
| Simple concurrency or scalable concurrency | Millions of lightweight fibers, blocking-style code, structured concurrency, no `async` split in the ecosystem |
| Native binaries or portability | Native builds for macOS, Linux and Windows on x64 and arm64, plus WebAssembly for browsers and the edge, all cross-compiled from any machine |
| A small language or a productive one | Validation, serialization, configuration, dependency injection, HTTP controllers, checked SQL, caching and retries built in and resolved at compile time |
| A new language or your existing code | `dovy migrate` translates existing projects automatically and proves the result with the project's own tests |

The bet is that **automatic, verified migration** is what lets a new language reach real systems, and that **native performance with an easy language** is what makes the move worth it.

## A taste

```dovy
@Derive(Json, Row)
@Table("todos")
value Todo(@Id id: Int, @Length(1..200) title: String, done: Bool = false)

@Repository
trait TodoRepo : Crud<Todo, Int>

@Controller("/todos")
@Component
class TodoApi(repo: TodoRepo) {
    @Get fun list(): Result<List<Todo>> = repo.all()
    @Get("/{id}") fun find(id: Int): Result<Todo?> = repo.find(id)        // null becomes 404
    @Post fun add(@Body todo: Todo): Result<Created<Todo>> = Ok(Created(repo.insert(todo)?))
}

fun main(): Result<Unit> = Server(port = 8080, openapi = true).serve(wire<TodoApi>()?)
```

Invalid input gets a 400 with every violation listed. The SQL is checked against the schema at build time. The dependency graph is resolved by the compiler. The OpenAPI document is generated from the same declarations. The result is one executable that starts in milliseconds.

## What is in the language

- **Values and classes.** `value` types are stored inline and copied; `class` types have identity. Value types give flat, cache-friendly memory with no object headers.
- **Null safety and errors as values.** `T?`, `?.`, `??` and narrowing; `Result` with postfix `?`. No exceptions.
- **Traits** that cover interfaces and abstract classes in one construct, with optional state and built-in delegation.
- **Enums with data and exhaustive `match`.**
- **Data classes without boilerplate.** No getters and setters; `@Data`, `@Builder`, `@Key`, `@Hidden` and generated equality, hashing, printing and copying.
- **Operator overloading** through a fixed set of traits, `@` for matrix products and multi-dimensional slicing, for mathematics and AI.
- **Compile-time code** instead of runtime reflection or macros: annotations, compile-time reflection and `@Derive`.
- **Interoperability** with C, C++, Rust, Python and Java libraries, with the C ABI as the hub.
- **Migration** from Java first, then Python, then PHP.
- **One tool**, `dovy`: build, run, test, format, lint, document, debug, profile, manage packages and migrate.

## Targets

These are goals. Nothing has been measured yet.

| Metric | Target |
|---|---|
| CPU-bound code, release build | Within 1.3x of equivalent Rust |
| Startup of a web service | Under 10 ms |
| Memory against the same service on a virtual machine | 2x to 5x lower |
| Incremental dev rebuild | Under 1 second |

## The specification

Start with [SPEC.md](SPEC.md). It links to:

- [Design foundations](spec/design-foundations.md): the 41 decisions that shape everything else, with the alternatives considered
- [A tour of Dovy](spec/00-tour.md): the language in fifteen minutes
- The language chapters, 1 to 14
- The ecosystem chapters: interoperability, migration, standard library, tooling, testing, debugging and [built-in conveniences](spec/24-conveniences.md)
- [Semantic rules and conformance](spec/25-semantics.md) and [versions, evolution and governance](spec/26-evolution.md)
- [The roadmap](spec/roadmap.md) and [the decision log](spec/decisions.md)

## Roadmap

Effort in months of full-time work, for one developer working with Claude (solo) and for four engineers working with Claude (team). Details and risks are in [the roadmap](spec/roadmap.md).

| Phase | Solo | Team | Ends with |
|---|---|---|---|
| 0. Foundation | 1 month | 2 weeks | A native "hello world" on macOS, Linux and Windows |
| 1. Core language | 10 to 14 months | 5 to 7 months | The whole language type-checks and runs natively, with a debugger |
| 2. Services | 6 to 9 months | 3 to 4 months | A real web service in one binary, with release builds and the built-in conveniences |
| 3. Migration demo | 6 to 9 months | 3 to 4 months | A real service migrated automatically, its tests passing, benchmarks published |
| 4. Usable 0.x | 16 to 22 months | 8 to 11 months | WebAssembly, package registry, second migration source, outside users |
| 5. 1.0 | 10 to 14 months | 5 to 7 months | Stability guarantee, complete conformance suite, long-term support |
| **Total to 1.0** | **about 4 to 5.75 years** | **about 2 to 3 years** | |

## Implementation

The compiler will be written in Rust, with Cranelift for fast development builds and LLVM for optimized release builds and WebAssembly. The first milestone is a "hello world" compiled to a native binary through Cranelift.

## How the project is funded

Dovy is fully open source, the migration tool included. The project is funded by a **hosted migration service**:

- **Free** for small projects and for open-source projects of any size.
- **Paid** for migrating whole code bases: the migration runs on the service's machines with the project's own test suite, iterates until the tests pass, and delivers a verified report.
- **Self-hosted enterprise** edition for code that may not leave the company, with support and guarantees.

What is sold is compute, verification at scale, support and guarantees. Nothing that makes a migration correct is held back from the open-source tool. Details are in [chapter 16](spec/16-migration.md#1611-the-migration-service).

## Licence

Copyright (c) 2026 Nassim MOUALEK.

Dovy is licensed under either of

- the MIT License ([LICENSE-MIT](LICENSE-MIT)), or
- the Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)),

at your option, with the [Dovy Runtime Library Exception](LICENSE-EXCEPTION) (see also [NOTICE](NOTICE)): programs compiled or migrated with Dovy can be distributed without any Dovy attribution notice.

Unless you state otherwise, any contribution you submit is licensed as above, without any additional terms.
