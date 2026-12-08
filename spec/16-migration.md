# 16. Migration from Java, Python, PHP and Rust

[Back to the index](../SPEC.md)

Automatic migration is a **Locked** requirement: it is how the language gets adopted. The design below is **Locked** as well.

## 16.1 The promise

```
dovy migrate ./my-spring-app --from java --out ./my-app-dovy
```

After migration the project's own tests pass, the program behaves the same on everything that was observed, and a report states the measured change in memory, startup time and throughput. Nothing in the result is trusted without having been tested, and the report says exactly what was tested and what was not.

### What "behaves the same" means

A migration is **accepted** when all of the following hold. `dovy migrate` exits with a failure status otherwise, and the report says which condition failed.

1. **Tests.** Every test of the original project that passed before passes after. The tests are translated by rule only; a test the rules cannot translate is run in its original language against the migrated program through the bridge, never rewritten by the LLM, so an application and its tests cannot be bent the same wrong way.
2. **Differential runs.** For every unit that was not translated purely by rule, and for every public entry point, the original and the migrated program are run on the same inputs and their observations compared: return values, failures and their kinds, and the ordered effects at the boundary (bytes written, queries sent, requests made). The inputs are those recorded while the original tests ran, plus generated edge cases for each parameter type: empty, zero, negative, extreme, non-ASCII, null where the source type allows it.
3. **Controlled environment.** During comparison the clock, the random source, the environment variables and the network are replaced by recorded ones, identical on both sides. Where order is not defined in the original, such as iteration of a hash map or the interleaving of threads, observations are compared as sets, and the report lists each place where this was done.
4. **Coverage floor.** A unit refined beyond its compatibility form (16.4) must have its changed lines executed by a test or a differential run. A refinement with no execution that could have refuted it is not kept: the absence of a failing test is not evidence.
5. **Nothing silent.** Every construct with no rule and no verified translation is left on the bridge and listed.

The report keeps five things apart, and never adds them into one figure: observed equivalence (conditions 1 and 2), the coverage those observations reach, constructs left on a bridge, units kept in compatibility form, and assumptions that were not verified, such as a type seen only in profiles. Performance figures are a separate section and are never a condition of acceptance.

## 16.2 Pipeline

1. **Parse with the source language's own front end**, to get a fully resolved, typed tree: the JDK compiler API for Java, the `ast` module plus a type checker for Python, a PHP parser plus a static analyser for PHP, and the Rust compiler's own front end for Rust, after macro expansion and type inference.
2. **Profile.** For Python and PHP (Java and Rust are fully typed and need no profiling), run the project's tests under a tracer and record the types actually seen at every function and field.
3. **Analyse.** See 16.3.
4. **Translate by rule.** A deterministic translator emits Dovy for every construct it has a rule for, with a source map to the original lines.
5. **Fill the gaps with an LLM**, only for constructs with no rule, and only inside the verification loop.
6. **Verify.** Run the original test suite and the differential runs of 16.1 against both versions and compare. A change that fails, or that no run exercised, is rejected and that unit falls back to its compatibility form.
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
| Rust types with `Drop`, whose drop point is observable | A `use` binding that closes at the same point as in Rust | A plain binding where the drop has no observable effect |
| Rust release-mode wrapping arithmetic | `wrappingAdd` and the like | Checked arithmetic where the range is proven, which is what Rust's debug builds already check |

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
| Lambdas, streams | Lambdas, fused collection pipelines, `Seq`, `parallel()` |
| Reactive streams and reactive web frameworks | `Seq` with concurrent stages, `Broadcast`, `Signal` ([chapter 28](28-collections-and-streams.md)) |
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

| Rust | Dovy |
|---|---|
| `struct` that is `Copy` or `Clone` with no interior mutability | `value` |
| `struct` shared through `Rc<T>`, or with `RefCell` and `Cell` | `class` |
| `Arc<Mutex<T>>`, `Arc<RwLock<T>>` | `shared class`, or `Mutex<T>` and `RwLock<T>` from `sync` |
| `Box<T>` | The value inline, or a `class` for recursive types |
| `&T` | A plain parameter; borrowing is inferred ([chapter 10](10-memory.md)) |
| `&mut T` | `inout` parameter, or `mut fun` on a value |
| Lifetimes | Removed; reference counting with borrow inference makes them unnecessary |
| `Drop` | `Closeable` |
| `trait`, `impl Trait for T` | `trait`, `extend T : Trait` |
| Associated types (`Iterator<Item = T>`) | Trait type parameters (`Iterator<T>`) |
| `dyn Trait`, `impl Trait` | A trait used as a type; a generic parameter |
| `enum`, `match`, `if let` | `enum`, `match`, `if x is Pattern` |
| `Option<T>` | `T?` |
| `Result<T, E>` and `?` | `Result<T, E>` and `?`, unchanged |
| `panic!`, `catch_unwind` | `fail`, `catchFailure` |
| Iterators and adapters | Fused pipelines and `Seq` ([chapter 28](28-collections-and-streams.md)) |
| `Vec`, `VecDeque`, `HashMap`, `HashSet`, `BTreeMap`, `BinaryHeap` | `List`, `Deque`, `Map`, `Set`, `SortedMap`, `PriorityQueue` |
| `String`, `&str`, slices | `String`, string and list slices |
| `#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]` | Generated members of `value`, or `@Data` |
| `#[derive(Serialize, Deserialize)]` | `@Derive(Json)` and the other formats |
| `macro_rules!` and procedural macros | Expanded by the Rust front end, then translated; common macros map directly: `println!` and `format!` to `print` and interpolation, `vec!` to a list literal, `assert!` to `assert` |
| `async fn`, `.await`, `tokio::spawn`, `select!` | Plain functions on fibers, `async` in a task scope, `select` over channels |
| `unsafe`, raw pointers | `unsafe`, `Ptr<T>` |
| `extern "C"`, `#[repr(C)]`, `#[no_mangle]` | `import c`, `@Layout(C)`, `@Export` |
| `#[cfg(...)]` | `@When(...)` |
| Modules and crates | Packages |
| `Cargo.toml`, workspaces, features | `dovy.toml`, workspaces, features |
| crates.io dependencies | A mapped Dovy package where one exists; otherwise kept through the Rust bridge of [chapter 15](15-interop.md#154-rust) as a `[rust-dependencies]` entry |
| `build.rs` | `[c-dependencies]` ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)) or compile-time code |

## 16.6 Libraries and frameworks

- **Interop first.** Migrated code keeps calling its original libraries through the Python or Java bridge. It works immediately. It keeps the cost of that runtime, so the gain is limited to the application's own code.
- **Framework mapping.** The most used frameworks are mapped to native Dovy libraries one at a time, in this order: Spring Boot (web, dependency injection, configuration), JPA and JDBC, Jackson, JUnit; FastAPI, Flask, Django, SQLAlchemy, pytest; then Laravel and Symfony; for Rust, serde, tokio, axum and actix-web, sqlx and Diesel, clap, thiserror and anyhow, tracing.
- A mapped framework is a Dovy library with the same concepts, plus translation rules for its annotations, configuration and idioms. The native targets of these mappings are the built-in conveniences of [chapter 24](24-conveniences.md), and the annotation mapping is in [chapter 13](13-annotations-and-comptime.md#138-migration-mapping).

## 16.7 The report

```
Migration report: shop-service (Java 21, Spring Boot 3)

Files migrated            1,284 of 1,284
Tests passing             2,117 of 2,117
Translated by rule        93.4 %
Translated with LLM        5.9 %     (all verified by tests)
Left on the Java bridge    0.7 %     (pdfbox, 3 call sites)

Differential runs         48,210 inputs, 0 differences
Lines executed            87.3 % of migrated lines
Compared as sets          14 places   (HashMap iteration)
Unverified assumptions     3          (listed below)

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

Every migrated declaration records the file and line it came from. Stack traces, the debugger and `dovy blame` can show the original Java, Python, PHP or Rust next to the Dovy code.

## 16.9 Expected gains, to be proven in Phase 3

| From | Speed | Memory | Note |
|---|---|---|---|
| Python | 10x to 100x on CPU-bound code | 3x to 10x lower | Largest gain, hardest migration |
| PHP | 3x to 20x | Lower | PHP 8 has a JIT; measure carefully |
| Java | Modest | 2x to 5x lower | The gains are memory, startup and the absence of pauses. Compare against GraalVM Native Image as well |
| Rust | Parity, within the 1.1x target of [chapter 27](27-performance.md) | Similar | The gains are code that is shorter and easier to change, faster dev builds and a smaller learning curve for the team. The report lists every place where reference counting was introduced and any loop that got slower |

## 16.10 Order

Java first, because static types make translation reliable. Then Python, where the gains are largest. Then PHP ([Q9](decisions.md#q9)) and Rust, in the same phase. Rust is fully typed and memory-safe, so its analyses are the simplest of the four: ownership already tells 16.3 what is a value, what is shared and what is mutated. The translation still makes real choices, listed in 16.5, and is verified like the others.

## 16.11 The migration service

`dovy migrate` is open source and runs anywhere. It is also offered in two other forms, with the same tool and the same results:

- **A hosted website.** A project is uploaded or connected from its repository, migrated with its own test suite on the service's machines, and returned with the full report, the translated tests and the history of each run.
- **A self-hosted installation** of the same service, for code that may not leave a company's network.

Both run the open-source tool unchanged: nothing that makes a migration correct exists only in the service. Uploaded code is used only for that migration, deleted on request, and never used to train models or to improve mappings without written consent.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
