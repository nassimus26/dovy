# 16. Migration from Java, Python and PHP

[Back to the index](../SPEC.md)

Automatic migration is a **Locked** requirement: it is how the language gets adopted. The design below is **Locked** as well.

## 16.1 The promise

```
dovy migrate ./my-spring-app --from java --out ./my-app-dovy
```

After migration the project's own tests pass, the program behaves the same, and a report states the measured change in memory, startup time and throughput. Nothing in the result is trusted without having been tested.

## 16.2 Pipeline

1. **Parse with the source language's own front end**, to get a fully resolved, typed tree: the JDK compiler API for Java, the `ast` module plus a type checker for Python, a PHP parser plus a static analyser for PHP.
2. **Profile.** For Python and PHP, run the project's tests under a tracer and record the types actually seen at every function and field.
3. **Analyse.** See 16.3.
4. **Translate by rule.** A deterministic translator emits Dovy for every construct it has a rule for, with a source map to the original lines.
5. **Fill the gaps with an LLM**, only for constructs with no rule, and only inside the verification loop.
6. **Verify.** Run the original test suite against both versions and compare. A change that fails is rejected and that unit falls back to its compatibility form.
7. **Report.**

## 16.3 Analyses

| Question | Evidence | Outcome |
|---|---|---|
| `value` or `class`? | Identity comparison, mutation through aliases, locking, cycles | Records, immutable DTOs and frozen dataclasses become values |
| Can it be null? | Annotations, null checks, assignments of null, profiling | `T` or `T?` |
| Is it shared between threads? | Escapes to executors, `synchronized`, concurrent collections | `class` or `shared class` |
| Is this collection aliased? | Whether a reference is stored or passed while also mutated | Native value collection or a reference collection |
| Interface or abstract class? | | `trait`, with state when it has fields |
| Does the exception escape? | Checked exceptions, catch sites | `Result` or the compatibility exception |
| What is the real type? | Static hints, then profiling | A static type, or `dyn` |
| Can this integer overflow or grow? | Range analysis | `Int`, wrapping arithmetic, or `BigInt` |

## 16.4 Compatibility libraries

Migrated code must keep its exact behaviour. Where a native Dovy construct behaves differently, the migrator uses a compatibility type that behaves as the original did.

| Source behaviour | Compatibility form | Refined to |
|---|---|---|
| Java collections with reference semantics | `compat.java.ArrayList` and others | `List<T>` where no aliasing is found |
| Java `String` indexed by UTF-16 unit | `compat.java.JString` | `String` where indexing is not used |
| Java wrapping arithmetic | `wrappingAdd` and the like | Checked arithmetic where the range is proven |
| Java exceptions | `compat.java.throw` and `tryCatch` | `Result` and `?` |
| Java `synchronized`, `volatile` | Explicit locks | `shared class`, `Atomic<T>` |
| Java reflection | A generated table of the members actually used | Compile-time reflection |
| Python unbounded integers | `BigInt` | `Int` where the range is proven |
| Python truthiness (`a or b`, `if x:`) | `compat.py.truthy` | `??` or an explicit test, only where the meanings coincide |
| Python and PHP dynamic objects | `dyn` | Static types from profiling |
| Python multiple inheritance | `compat.py` objects | Traits where the bases have no state |
| PHP arrays (ordered map and list at once) | `compat.php.Array` | `List<T>` or `Map<K, V>` |
| PHP loose comparison (`==`) | `compat.php.looseEq` | `==` where the types are known |

`dovy migrate --refine` can be run repeatedly. Each run replaces more compatibility forms with native ones, verifies again, and updates the percentage in the report.

## 16.5 Construct mapping

| Java | Dovy |
|---|---|
| `record`, immutable class | `value` |
| `class` | `class`, or `shared class` |
| `interface`, `abstract class` | `trait` |
| `enum`, `sealed` hierarchy | `enum` |
| `Optional<T>`, `@Nullable T` | `T?` |
| Generics with wildcards | Generics with `in`/`out` |
| Lambdas, streams | Lambdas, collection pipelines |
| `try`-with-resources | `use` |
| `Thread`, `ExecutorService`, `CompletableFuture` | Fibers, `async`, `await` |
| Annotations | Annotations |
| Overloaded methods | One function with defaults, or distinct names |
| `static` members | `static` members, or top-level functions |
| Inner class | Nested type with an explicit outer field |

| Python | Dovy |
|---|---|
| `@dataclass(frozen=True)`, `NamedTuple` | `value` |
| `class` | `class` |
| `Protocol`, `ABC` | `trait` |
| `Enum` | `enum` |
| `Optional[T]` | `T?` |
| Comprehensions | Pipelines |
| Generators | `seq { yield(...) }` |
| `with` | `use` |
| `async`/`await`, `asyncio` | Fibers; `await` only on tasks |
| Decorators | Annotations with `wrap` |
| `try`/`except` | `Result`, `match` |
| `*args`, `**kwargs` | Variadic and named parameters; `dyn` when truly dynamic |

PHP follows the Java mapping for classes, interfaces and visibility, and the Python mapping for dynamic typing.

## 16.6 Libraries and frameworks

- **Interop first.** Migrated code keeps calling its original libraries through the Python or Java bridge. It works immediately. It keeps the cost of that runtime, so the gain is limited to the application's own code.
- **Framework mapping.** The most used frameworks are mapped to native Dovy libraries one at a time, in this order: Spring Boot (web, dependency injection, configuration), JPA and JDBC, Jackson, JUnit; FastAPI, Flask, Django, SQLAlchemy, pytest; then Laravel and Symfony.
- A mapped framework is a Dovy library with the same concepts, plus translation rules for its annotations, configuration and idioms. The native targets of these mappings are the built-in conveniences of [chapter 24](24-conveniences.md), and the annotation mapping is in [chapter 13](13-annotations-and-comptime.md#138-migration-mapping).

## 16.7 The report

```
Migration report: shop-service (Java 21, Spring Boot 3)

Files migrated            1,284 of 1,284
Tests passing             2,117 of 2,117
Translated by rule        93.4 %
Translated with LLM        5.9 %     (all verified by tests)
Left on the Java bridge    0.7 %     (pdfbox, 3 call sites)

Types   value 412   class 506   shared class 61   trait 148   enum 37
Native collections 88 %   compatibility collections 12 %

                    before      after
Memory at rest      410 MB      96 MB
Startup             3.8 s       0.04 s
Throughput (p50)    11.2k rps   13.9k rps
Latency (p99)       48 ms       9 ms
```

The figures above illustrate the format. They are not measurements.

## 16.8 Source maps

Every migrated declaration records the file and line it came from. Stack traces, the debugger and `dovy blame` can show the original Java, Python or PHP next to the Dovy code.

## 16.9 Expected gains, to be proven in Phase 3

| From | Speed | Memory | Note |
|---|---|---|---|
| Python | 10x to 100x on CPU-bound code | 3x to 10x lower | Largest gain, hardest migration |
| PHP | 3x to 20x | Lower | PHP 8 has a JIT; measure carefully |
| Java | Modest | 2x to 5x lower | The gains are memory, startup and the absence of pauses. Compare against GraalVM Native Image as well |

## 16.10 Order

Java first, because static types make translation reliable. Then Python, where the gains are largest. Then PHP ([Q9](open-questions.md)).

## 16.11 The migration service

`dovy migrate` is open source and runs anywhere. The project also offers it as a hosted service, which is how Dovy is funded.

| Plan | For | Includes |
|---|---|---|
| Free | Individuals, evaluation, open-source projects | Projects up to 20,000 lines, the full report, the translated tests |
| Pay per project | Teams moving one code base | Whole code bases of any size, migration runs on the service's machines with the project's test suite, iterations until the tests pass, a verified report |
| Subscription | Organizations migrating many services | Continuous migration of a code base that keeps changing until the switch, framework mappings for their in-house libraries, priority support |
| Self-hosted enterprise | Code that may not leave the company | The service installed inside the company's network, with the same verification, support and an agreed response time |

- **The tool is the same everywhere.** The service adds compute for large test suites, verification at scale, the dashboard and report history, mappings maintained for popular frameworks, support and contractual guarantees. Nothing that makes a migration correct is held back from the open-source tool.
- **Code stays the customer's.** Uploaded code is used only for that migration, deleted on request and at the end of the contract, and never used to train models or improve mappings without written consent.
- **Free for open source.** Public open-source projects are migrated free of charge at any size, because every migrated library grows the ecosystem.
