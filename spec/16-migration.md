# 16. Migration from Java, Python, PHP and Rust

[Back to the index](../SPEC.md)

Automatic migration is a **Locked** requirement: it is how the language gets adopted. The design below is **Locked** as well.

Dovy does not write and maintain a translator for each source language. Translation is done by a large language model, the user's choice of model; what Dovy builds and keeps current is everything that makes the model's result trustworthy: the acceptance conditions of 16.1 and the harness that checks them, the analyses that guide and check each translation (16.3), the compatibility libraries (16.4), the bridges of [chapter 15](15-interop.md), and a porting kit that teaches Dovy to the model (16.12). When a source language gains a feature, or Dovy does, the kit changes, not a compiler (16.13).

## 16.1 The promise

```
dovy migrate ./my-spring-app --from java --out ./my-app-dovy
```

After migration the project's own tests pass, the program behaves the same on everything that was observed, and a report states the measured change in memory, startup time and throughput. Nothing in the result is trusted without having been tested, and the report says exactly what was tested and what was not.

### What "behaves the same" means

A migration is **accepted** when all of the following hold. `dovy migrate` exits with a failure status otherwise, and the report says which condition failed.

1. **Tests.** Every test of the original project that passed before passes after. The original tests decide acceptance unchanged: they run in their original language against the migrated program, through the bridge or at its boundary (HTTP, command line, database), and are never rewritten by the model that translated the application, so an application and its tests cannot be bent the same wrong way. Translated tests ([19.13](19-testing.md#1913-migrated-tests)) are delivered as well and must agree with the originals, but they never decide acceptance.
2. **Differential runs.** For every unit and every public entry point, the original and the migrated program are run on the same inputs and their observations compared: return values, failures and their kinds, and the ordered effects at the boundary (bytes written, queries sent, requests made). The inputs are those recorded while the original tests ran, plus generated edge cases for each parameter type: empty, zero, negative, extreme, non-ASCII, null where the source type allows it.
3. **Controlled environment.** During comparison the clock, the random source, the environment variables and the network are replaced by recorded ones, identical on both sides. Where order is not defined in the original, such as iteration of a hash map or the interleaving of threads, observations are compared as sets, and the report lists each place where this was done.
4. **Coverage floor.** A unit refined beyond its compatibility form (16.4) must have its changed lines executed by a test or a differential run. A refinement with no execution that could have refuted it is not kept: the absence of a failing test is not evidence.
5. **Nothing silent.** Every construct with no rule and no verified translation is left on the bridge and listed.

The report keeps five things apart, and never adds them into one figure: observed equivalence (conditions 1 and 2), the coverage those observations reach, constructs left on a bridge, units kept in compatibility form, and assumptions that were not verified, such as a type seen only in profiles. Performance figures are a separate section and are never a condition of acceptance.

## 16.2 Pipeline

1. **Index with the source language's own tools**, never a front end of Dovy's: the JDK compiler API for Java, the `ast` module plus a type checker for Python, a PHP static analyser for PHP, and the Rust compiler's own front end for Rust, after macro expansion and type inference. The index holds what translation and checking need: units and their dependencies, signatures and resolved types, entry points, tests, and build files. For Java it also takes what the Native Image ecosystem already computes: the reachability metadata that GraalVM's tracing agent records while the tests run (each reflective access, proxy and resource actually used), which becomes the member table of 16.4, and, for Spring Boot, the plain Java that Spring's ahead-of-time engine generates in place of run-time dependency injection and configuration, which the model translates instead of the reflective original.
2. **Profile.** For Python and PHP (Java and Rust are fully typed and need no profiling), run the project's tests under a tracer and record the types actually seen at every function and field, and the inputs that 16.1 replays. `dovy migrate profile --from python script.py` runs a program so (on Python 3.12 or newer, through `sys.monitoring`, with only the files under the script's directory or `--root` traced), writes what it saw to `dovy-profile.json` and prints the Dovy signatures it suggests: one type seen gives that type, `int` with `float` gives `f64`, `None` makes a type nullable, an integer past 64 bits gives `BigInt`, a generator gives `Seq<T>`, names become `camelCase`, and anything seen with several types stays `dyn`. With `--tests FILE` it also writes the inputs to replay: for each module-level function, and each method of a module-level class called on an instance, up to three calls whose arguments and result have Dovy literals become `test` blocks that call the translation and expect the original's result. The program's dataclasses and named tuples are written as constructor calls, so a method is called on the receiver the original saw and the fields the call changed are checked after it, and an argument the call changed in place is passed with `&` from a variable that the test checks after the call (the signature shows that parameter `inout`); in a result only frozen ones, which become values compared by contents, are written. An object of another class of the program is written as the constructor call that made it (its `__init__` arguments), as long as its attributes are unchanged since, so a method is called on it too; such an object is never written as a result, since it compares by identity. A function that only ever returned `None` is called without a check of its result.
3. **Analyse.** See 16.3. The results are facts given to the model and checked afterwards.
4. **Translate with a model**, one unit at a time in dependency order. The model receives the unit, the facts the index and the analyses hold about it, the Dovy signatures of what it depends on, and the porting kit (16.12). It returns Dovy code and a source map to the original lines.
5. **Check.** The unit must compile, keep the public signatures the index records, and agree with the analyses: a parameter that can be null must be `T?`, a type shared between threads must be a `shared class`, and so on. A departure the model does not justify in a comment is rejected.
6. **Verify.** Run the original test suite and the differential runs of 16.1 against both versions and compare. A unit that fails is translated again with the failure in hand, up to a limit; then it falls back to its compatibility form, or stays on the bridge, and is listed.
7. **Report.**

**Status:** for Python, `dovy migrate --from python FILES... --model-command CMD` runs steps 1, 3, 4, 5 and part of 6. Python's `ast` module splits each file into units (top-level functions and classes, and the module's remaining statements), which are translated in dependency order, each prompt carrying the rules, the types `--types dovy-profile.json` recorded for the unit, the Dovy already written for the units it uses, the Python, and the guide for Python developers. The model is any command that reads a prompt on standard input and prints Dovy (`DOVY_MIGRATE_MODEL` by default), such as a model's command-line client, so no model or provider is built in; Markdown fences in its answer are dropped. The result is a project with one file per Python file (the first is `main.dovy`), each part preceded by a comment naming its original lines, then `dovy check`ed; with `--tests` the recorded tests of `dovy migrate profile --tests` must pass, and with `--compare` the first file run by Python and the translation run by `dovy run` must print the same. A unit that does not compile (the diagnostic's line falls in its part) or whose recorded tests fail is translated again with its previous answer and the failure in the prompt, up to `--retries` times (2 by default); of the failing units, only those whose own dependencies pass are retried each round, since a wrong dependency fails its users too. `--dry-run` writes the prompts instead (`prompts/001-name.txt`, in order). It ends with the report of 16.7 (`migration-report.txt`): files and units, the model command, the share translated on a later attempt, the recorded tests passing, whether the output was compared, the types taken only from the profile as unverified assumptions, the `compat.py` forms kept, the share of the original's statements the profiled run executed (the inputs the recorded tests replay), the share of the translation's lines the recorded tests run (`dovy test --coverage`), the types declared by kind, and, with `--compare`, the run time and peak memory of the original under Python and of the translation built for release (best of three runs without input; memory where the platform reports it). The analyses of 16.3 come from the same `ast`: a frozen dataclass, a `NamedTuple` or a dataclass no method changes is a `value`, a class whose attributes change after construction or whose instances compare by identity a `class`, and one that takes a `Lock`, `RLock` or `Condition` a `shared class`; a parameter that defaults to `None` or is tested against it is nullable, as is a result that is `None` on some paths; a parameter whose object the function changes in place (a mutating method such as `append` or `update`, an item assigned or deleted, `+=` of a list) without rebinding it first is `inout`; a list an object keeps as it was given and changes in place is pointed to `compat.py.PyList`, since the caller sees the change in Python; a power with a variable exponent, or a name multiplied or shifted left inside a loop, may outgrow 64 bits and is told to the model as `BigInt` unless its range fits (the profile settles the type where it saw such a value); an exception the program catches somewhere becomes `Result<T, PyError>`, one nothing catches a failure. They are given to the model as facts, and checked in its answer: a departure from a nullable, `inout`, value, class or shared fact is a failure retried like a compile error, unless a `// departs:` comment naming the fact's subject says why. A function that still fails after its retries stays in Python (step 6): its file's imports, functions and classes are written to `python/<file>_original.py`, which the program finds (chapter 15), and the function becomes a stub with the profiled signature (`dyn` where none was seen) and the original's defaults that calls the original and converts its result with `as`; each round bridges what newly fails, and the report lists the share and the names left on the bridge. The module's code, classes and functions that change an argument in place cannot be bridged, and `--strict` fails instead of bridging. Not yet: compatibility fallbacks.

The pipeline is deterministic everywhere except step 4, and step 4 decides nothing on its own: every unit it produces is kept only if steps 5 and 6 accept it. Two runs with different models may produce different code; both are accepted by the same conditions, and the report names the model.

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
| Python unbounded integers, and `//` and `%` on them | `BigInt`, `compat.py.floorDivBig` and `modBig` | `Int` where the range is proven |
| Python lists an object keeps and changes while its caller still reads them | `compat.py.PyList<T>` (one list for every holder: `append`, `get` and `set` with negative indices, `pop`, `addAll`, `clear`) | `List<T>` where no second holder reads it |
| Python truthiness (`a or b`, `if x:`) | `compat.py.truthy` | `??` or an explicit test, only where the meanings coincide |
| Python and PHP dynamic objects | `dyn` | Static types from profiling |
| Python multiple inheritance | `compat.py` objects (`PyClass`, `PyObject`: C3 method resolution order, cooperative `super()`, instance and class attributes, `isinstance`) | Traits where the bases have no state |
| Python `//` and `%` (floor division, the divisor's sign) | `compat.py.floorDiv`, `mod`, `floorDivFloat`, `modFloat` | `/` and `%` where the operands are known not to be negative |
| Python `round` (ties to even), negative indices, slices, `range` | `compat.py.round`, `at`, `slice`, `range` | `Int(x.round())`, `list[i]`, `slice` and `..<` where the bounds are known |
| Python `str` of a float (`4.0`, `1e-05`), `repr` of strings, tuples, lists, dicts, `None` and dataclasses | `compat.py.str`, `repr` | Dovy's own formatting where the text is not compared |
| Python `int(text)` (whitespace, underscores, no `0x`), `text.split()` (runs of whitespace) | `compat.py.int`, `split` | `toInt()`, `split(" ")` where the text is known to be plain |
| Python string methods counted in characters or with their own rules (`find` and `rfind` giving -1, `count`, `partition`, `rpartition`, `rsplit` with `maxsplit`, `strip` with characters, `zfill`, `title`, `isdigit`, `splitlines`) | `compat.py.find`, `rfind`, `count`, `partition`, `rpartition`, `rsplit`, `strip`, `lstrip`, `rstrip`, `zfill`, `title`, `isdigit`, `splitlines` | `indexOf`, `split`, `trim`, `padStart` and `lines` where the text and its uses make them agree |
| Python `format(x, spec)` and f-string `{x:spec}` (rounding from the exact binary value, ties to even; fill, alignment, sign, grouping, `f e g %`, `d x o b`) | `compat.py.format` | Dovy's own formatting where the text is not compared |
| Python exceptions a caller catches | `Result<T, compat.py.PyError>`, the error named after the exception's class | A specific error type per failure |
| PHP arrays (ordered map and list at once) | `compat.php.Array` | `List<T>` or `Map<K, V>` |
| PHP loose comparison (`==`) | `compat.php.looseEq` | `==` where the types are known |
| Rust types with `Drop`, whose drop point is observable | A `use` binding that closes at the same point as in Rust | A plain binding where the drop has no observable effect |
| Rust release-mode wrapping arithmetic | `wrappingAdd` and the like | Checked arithmetic where the range is proven, which is what Rust's debug builds already check |

`dovy migrate --refine` can be run repeatedly. Each run replaces more compatibility forms with native ones, verifies again, and updates the percentage in the report.

## 16.5 Construct mapping

These tables are part of the porting kit (16.12). The model is told to follow them, and the check of step 5 in 16.2 rejects a translation that departs from them without a stated reason.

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
- **PyTorch** is mapped to the `tensor` and `ml` packages (14.7, 14.9), which keep its layouts and names so that checkpoints load unchanged:

  | PyTorch | Dovy |
  |---|---|
  | `torch.tensor`, `zeros`, `ones`, `arange`, `eye`, `randn`, `rand` | `tensor.tensor`, `zeros`, `ones`, `arange`, `eye`, `randn`, `uniform` (seeded) |
  | `x @ y`, `x.T`, `x.transpose(a, b)`, `x.reshape`, `x.view`, `x[i]`, `x[idx]` | `x @ y`, `x.t`, `x.transposed(a, b)`, `x.reshaped`, `x.reshaped`, `x.row(i)`, `x.rows(idx)` |
  | `x.sum(dim, keepdim)`, `mean`, `max`, `argmax`, `softmax` | `x.sum(axis, keep)`, `mean`, `max`, `argmax`, `softmax` |
  | `numpy.load`, `numpy.save`, `np.memmap` rows | `loadNpy`, `saveNpy`, `openNpy(path).rows` |
  | `nn.Linear`, `Embedding`, `LayerNorm`, `Dropout`, `Conv2d`, `BatchNorm2d`, `MaxPool2d`, `AvgPool2d`, `AdaptiveAvgPool2d(1)`, `Flatten`, `MultiheadAttention`, `ReLU`, `Tanh`, `GELU(approximate="tanh")`, `Sigmoid`, `Sequential` | `ml.Linear`, `Embedding`, `LayerNorm`, `Dropout`, `Conv2d`, `BatchNorm2d`, `MaxPool2d`, `AvgPool2d`, `GlobalAvgPool`, `Flatten`, `MultiHeadAttention` (batch first, separate projections), `ReLU`, `Tanh`, `GELU`, `Sigmoid`, `Sequential` |
  | `F.mse_loss`, `F.cross_entropy`, `F.binary_cross_entropy_with_logits` | `ml.mse`, `crossEntropy`, `binaryCrossEntropy` |
  | `optim.SGD(momentum)`, `Adam`, `AdamW`, `clip_grad_norm_`, `CosineAnnealingLR` with warm-up | `ml.SGD`, `Adam`, `Adam(weightDecay = ...)`, `clipGradients`, `cosineRate` |
  | `loss.backward()`, `opt.step()`, `opt.zero_grad()` | `model.backward(loss.grad)`, `opt.step()` (which clears the gradients) |
  | `model.train()`, `model.eval()`, `state_dict` | `model.train(true)`, `model.train(false)`, `save` and `load` (safetensors, the same keys) |
  | `DataLoader(shuffle=True)`, `torch.cuda.amp.GradScaler`, `torch.autocast(dtype=torch.bfloat16)` | `Batches.each(prefetch)` or `FileBatches`, `LossScaler`, `model.autocast(Precision.Bf16)` |

  `loss.backward()` becomes an explicit call on the model until `@Differentiable` (27.8) is compiled, and `nn.MultiheadAttention`'s packed `in_proj_weight` and `in_proj_bias` are split into `query`, `key` and `value` and its `out_proj` named `output` when a checkpoint is read with `ml.loadTorch` (or its names converted with `fromTorch`).
- A mapped framework is a Dovy library with the same concepts, plus a section of the porting kit (16.12) for its annotations, configuration and idioms. The native targets of these mappings are the built-in conveniences of [chapter 24](24-conveniences.md), and the annotation mapping is in [chapter 13](13-annotations-and-comptime.md#138-migration-mapping).

## 16.7 The report

```
Migration report: shop-service (Java 21, Spring Boot 3)

Files migrated            1,284 of 1,284
Tests passing             2,117 of 2,117
Model                     the user's choice, named here
Translated                99.3 %     (all verified; 2.1 % on a second attempt)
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

## 16.9 Expected gains, to be proven in Phase 7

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

Both run the open-source tool unchanged: nothing that makes a migration correct exists only in the service. Uploaded code is used only for that migration, deleted on request, and never used to train models or to improve mappings without written consent. The self-hosted installation can use a model that also runs inside the network.

## 16.12 The porting kit

The porting kit is what a model needs to write good Dovy from a given language, kept with the compiler and released with it:

- **The language, in a form a model reads well:** the specification, the grammar of [chapter 22](22-grammar.md), and a short "Dovy for Java (Python, PHP, Rust) developers" for each source language.
- **The idiom tables** of 16.5 and 13.8, and for each mapped framework (16.6) its concepts in Dovy with examples.
- **The compatibility libraries** of 16.4, with when to use each form and when to refine it.
- **Pairs of original and translated code**, covering every row of the tables. They are part of the conformance suite: each translated side must compile and behave like its original on every release, so a kit that falls behind the language fails the build instead of misleading a model. They live in `tests/porting/<language>/`, as `name.py` beside `name.dovy`, and a test runs both sides and compares what they print.

`dovy migrate kit --from python` writes the kit for a language to a directory (`--out`, by default `dovy-kit-<language>`: an index telling the model what to read and the rules a translation follows, the specification, the guide for the language's developers, the compatibility library's source and the pairs; the files are compiled into `dovy`, so a kit matches the compiler that wrote it), so that any tool that drives a model can use it, and `dovy lsp` serves it to editors and agents. `dovy migrate` uses the same kit. The model is configured once (`dovy migrate --model`, or `[migrate] model` in the user's configuration): a hosted model, or a local one for code that may not leave the machine.

## 16.13 What Dovy maintains

Translators written by hand for each source language and framework would have to cover all of each language and follow every release of it, and of Dovy, for as long as migration is offered. Dovy maintains instead:

| Part | Changes when |
|---|---|
| The harness of 16.1 and the report | Rarely: it compares programs at their boundary and does not depend on the source language beyond running its tests |
| The index and the analyses of 16.3 | A source language changes its type system; they use that language's own tools, which follow its releases |
| The compatibility libraries and the bridges | A source language changes a behaviour the libraries reproduce |
| The porting kit | Dovy or a source language changes; its pairs of examples fail the build until it is updated |

The work that grows with each language is therefore a kit, a compatibility library and a bridge, not a compiler. The quality of translation follows the models as they improve, at no cost to the project, while the guarantee stays where it was: nothing is kept that the original tests and the differential runs did not accept.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
