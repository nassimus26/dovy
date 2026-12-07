# Dovy specification and README review

Reviewed: 7 December 2026  
Baseline: Draft 0.3 and the current working-tree documents, including local edits.

## Assessment

Dovy has a clear product direction: readable native code, automatic memory management, services with little boilerplate, and migration from existing applications. The separation of values and identity objects, explicit `Result` handling, structured concurrency, and source-linked design decisions gives the project a useful foundation.

The main weakness is that the documents present an implementation-ready, fully settled specification while several rules contradict one another or leave observable behaviour undecided. Resolving those boundaries will help more than adding features. My recommendation is to prioritize a consistent core contract, an accurate implementation-status page, and executable examples before expanding the language surface.

This review covers `README.md`, `SPEC.md`, chapters 00–28, the foundations, settled questions, decision log and roadmap. Selected compiler files and conformance-test sources were inspected to check the documentation's status claims. This is a document/design review, not a compiler correctness audit: no compiler tests or benchmarks were run, and external platform/library claims were not independently verified. Statements marked “Locked” are reviewed as project design decisions, not treated as instructions restricting this review.

Priority: **P1** = resolve before implementing or relying on the affected contract; **P2** = important documentation or design clarification. Recommendations below are proposals, not changes to the specification.

## README review

### R1 — P1: The implementation status is stale

**Sources:** [README status and implementation](README.md), [SPEC introduction](SPEC.md), [CLI source](crates/dovy_cli/src/main.rs), [build tests](crates/dovy_cli/tests/build.rs), [conformance harness](crates/dovy_cli/tests/conformance.rs).

Both entry documents say there is no compiler. The repository already contains a CLI with build/run/check commands, a parser, a type checker, MIR, a Cranelift backend, a runtime, and native-build test sources. The decision log also describes semantics settled by the first compiler. That does not establish that the full specification works, but it does establish that “no compiler yet” is outdated.

**Recommendation:** say “early compiler implementation; Draft 0.3 describes the intended language” and add a compact implemented/partial/planned feature table. Include developer build/run instructions and platform prerequisites verified against the current implementation. Keep performance figures explicitly labelled as unmeasured targets.

### R2 — P1: The flagship service is not self-contained under the documented rules

**Sources:** [README, “A taste”](README.md), [dependency injection and controllers, §§24.4–24.6](spec/24-conveniences.md), [sharing rules, §11.5](spec/11-concurrency.md), [prelude, §12.2](spec/12-modules-and-packages.md).

The example is called a complete service, but it supplies no database pool provider, schema/migrations, SQL manifest configuration, or explicit database dependency. Some names such as `Server`, `Config` and `wire` are not in the listed prelude; chapter 24 explicitly adds annotations, but does not clearly say it imports these ordinary API names too. The tour includes a pool provider that the README omits.

More fundamentally, `TodoApi` is a plain class constructed in `main`, while requests run on separate fibers and plain class instances cannot cross fibers. This same pattern appears in chapter 24. A generated controller adapter needs a defined sharing/construction strategy.

**Recommendation:** provide a small complete example project, including its manifest and migration. Decide whether controllers must be `shared class` instances or are instantiated inside each request fiber, then align the README and chapter 24. If brevity is preferred, label the listing an illustrative excerpt and link the missing setup.

### R3 — P2: Qualify the strongest promises

**Sources:** [README comparison table and migration section](README.md), [memory, §§10.4–10.5](spec/10-memory.md), [migration, §§16.1–16.4 and 16.9](spec/16-migration.md).

“No pauses” is stronger than the memory design specifies: reference-count destruction and per-fiber cycle collection still perform work, and no maximum duration is defined. “Proves the result with the project's own tests” overstates what a passing test suite establishes. The Python speed range is more carefully qualified as CPU-bound in chapter 16 than in the README.

**Recommendation:** describe the absence of a global tracing-collector pause, acknowledge reclamation cost, call migration “validated against the project's tests,” and retain workload qualifiers beside projected speedups. Keep ambition separate from evidence throughout the README.

## Specification review

### S1 — P1: The normative grammar does not describe the advertised language

**Sources:** [grammar, §§22.1, 22.3, 22.6–22.8](spec/22-grammar.md), [subjectless match, §8.2](spec/08-control-flow.md), [schema imports, §18.8](spec/18-tooling.md), [WebAssembly imports, §23.5](spec/23-targets-and-execution.md).

Concrete discrepancies:

- `Foreign` allows only `c`, `py`, and `java`; other chapters require `js`, `wit`, `proto`, `openapi`, and `sql` imports.
- `Match` requires a subject and pattern arms; chapter 8 also specifies subjectless Boolean-condition arms. Because `RangeExpr` can derive an empty expression, the grammar may accidentally admit a missing subject, but it still does not correctly define this construct.
- `RangeExpr = [ Additive ] [ ... ]` makes the entire expression hierarchy nullable. A range must contain an operand or a range operator; an empty expression should not be accepted accidentally.
- `Postfix` accepts `.` followed only by `Ident`, although tuple access uses `pair.0`.
- Explicit type arguments are part of `Call` only when followed by parentheses; §22.8 and §28.10 require an instantiated function reference such as `json.decodeEach<Event>` without a call.
- `Primary` requires an expression inside parentheses, but §27.7 uses `Ok(())`. Choose whether `()` is the unit literal and specify it directly.
- Top-level extension properties are described in §3.8, but `TopDecl` does not include `Property`.

**Recommendation:** make these explicit productions and add positive and negative syntax fixtures for each. Since §25.1 gives this grammar precedence over the prose, these are specification defects rather than optional parser conveniences.

### S2 — P1: Inference rules contradict the examples

**Sources:** [§§2.17](spec/02-types.md), [3.3](spec/03-bindings-and-functions.md), [21.3](spec/21-implementation.md), [25.4](spec/25-semantics.md).

Chapter 2 permits expression-bodied functions to infer return types. Chapter 25 requires written signatures for functions and non-literal top-level initializers, while chapter 21 says signatures are fully annotated. Many examples use inferred expression-bodied functions and top-level calls. Chapter 3 also says a return type can be omitted only for an expression body, immediately after showing a block-bodied `log` returning implicit `Unit`.

**Recommendation:** explicitly allow implicit `Unit` for block bodies, decide which expression-bodied/public functions may infer their result, and define the resulting incremental dependency edges. Do not promise that changing an inferred result can never affect another function's type checking.

### S3 — P1: Value semantics need rules for references inside values

**Sources:** [§§2.4–2.5](spec/02-types.md), [§3.4](spec/03-bindings-and-functions.md), [§10.3](spec/10-memory.md).

“Mutation never affects another binding” is too broad when a value contains a class reference. Consider `value Wrapper(item: Account)`: copying the wrapper naturally copies the reference, so changing `copy.item.balance` can be observed through the original wrapper. The specification does not state whether it intends shallow copying, deep cloning, or a restriction on such fields.

**Recommendation:** specify that copying preserves identity of reference-typed fields unless a different policy is intended. Distinguish mutation of the wrapper's own storage from mutation of a referenced object, and add an example demonstrating both.

### S4 — P1: Stateful traits conflict with value mutability and method naming

**Sources:** [§§2.13–2.14](spec/02-types.md), [§3.5](spec/03-bindings-and-functions.md), [§§4.3, 4.7](spec/04-type-members.md), [§5.3](spec/05-traits-and-inheritance.md), [§25.3](spec/25-semantics.md).

The stateful `Entity` trait changes `version` in an ordinary `fun touch()`, and a `value Sku` implements that trait. Value mutation elsewhere requires `mut fun` and a mutable receiver. It is unclear whether an immutable `Sku` can call the inherited method.

Separately, multiple implementations such as `Mul<Matrix, Matrix>` and `Mul<f64, Matrix>` require methods with the same name, while overloading and duplicate names in one scope are prohibited. The coherence rule also says “for any type and trait” without distinguishing trait arguments. Allowing an implementation in the package of any trait argument does not by itself prevent competing packages from defining the same implementation.

**Recommendation:** define receiver mutability for trait methods, implementation identity including all generic arguments, syntax for colliding trait members, and explicit overlap rejection. Add fixtures spanning independently authored packages.

### S5 — P1: Fallible streams lack a type-level error contract

**Sources:** [§8.6](spec/08-control-flow.md), [§9.4](spec/09-errors.md), [§§28.2, 28.6–28.10](spec/28-collections-and-streams.md).

`Seq<T>` exposes elements through the iterator model, whose `next()` returns `T?`. Examples nevertheless use `?` inside a sequence or `mapConcurrent` lambda, and chapter 28 says a stage error reaches its consumer as an `Err`. There is no defined error channel in `Seq<T>`, no specified fallible iterator result, and no rule explaining how `for` or terminal operations propagate that error.

**Recommendation:** choose and specify a contract, for example a fallible iterator result, a sequence error parameter, or `Seq<Result<T, E>>`. Show the exact types of `mapConcurrent`, `retry`, `toList`, and `writeTo`, and examples covering success, failure, cancellation, and early termination. Keep expected I/O errors distinct from `fail` unwinding.

### S6 — P1: Shared-object protection must cover all access paths

**Sources:** [visibility, §6.2](spec/06-visibility.md), [§§11.5–11.8](spec/11-concurrency.md), [§25.6](spec/25-semantics.md).

Automatic locking is described for methods and properties that access mutable fields, but fields can also be accessed directly. The rules do not define how an external `counter.n += 1`, an `inout` argument referring to shared storage, or a reference escaping a locked callback is synchronized. Lazy initialization and weak-reference reads in shared objects need rules too.

**Recommendation:** define lowering and lock duration for direct reads, writes and compound assignments; decide whether mutable access to shared storage can escape a call; and state how reentrancy, suspension and cancellation interact with those locks. This is necessary to substantiate the safe-code data-race guarantee.

### S7 — P1: Concurrent-collection guarantees contradict one another

**Sources:** [§28.4](spec/28-collections-and-streams.md), [§25.6](spec/25-semantics.md).

The definition of fine-grained locking says locks are never held across user code. The same section says `getOrPut`, `compute`, and `merge` invoke user lambdas while holding a bin lock. In a language where any function can park, “must be short” does not define an enforceable contract.

The atomic table also labels operations wait-free while explicitly allowing a retry-loop implementation described as lock-free. Chapter 25 promises sequential consistency for safe code, then permits weaker atomic orders in safe code.

**Recommendation:** choose a callback policy and explain recursive access and suspension; qualify progress guarantees by operation and target; and limit the sequential-consistency promise to the relevant synchronization discipline. Specify whether allocation, reclamation and arbitrary user equality/hash code are included in each progress guarantee.

### S8 — P1: Zero-copy foreign views need ownership and mutation rules

**Sources:** [§§14.6–14.7](spec/14-numerics-and-ai.md), [§§15.3, 15.9](spec/15-interop.md), [§3.4](spec/03-bindings-and-functions.md).

The interop chapters promise views of the same memory for Dovy value collections and foreign arrays. They do not explain what happens when Python retains a writable view, Dovy copies or resizes the collection, another fiber reads a snapshot, or a GPU operation outlives the initiating call. Pinning for the duration of a call does not define ownership after the foreign library retains a buffer.

**Recommendation:** distinguish immutable borrowed views, scoped mutable views, retained handles, and ownership transfers. Specify lifetime, copy-on-write detachment, GPU completion and error rules. Make zero-copy conditional on satisfying those contracts.

### S9 — P1: The AOT-only promise conflicts with runtime tensor compilation

**Sources:** [foundation F1](spec/design-foundations.md), [§23.1](spec/23-targets-and-execution.md), [§27.6](spec/27-performance.md), [§12.11](spec/12-modules-and-packages.md).

Chapter 23 excludes JIT compilation and generation of executable code in deployed programs. Chapter 27 requires a runtime graph compiler for dynamically built tensor expressions. The execution-model exceptions also mention Java but omit embedded Python and optional WebAssembly hosting, which are specified elsewhere.

**Recommendation:** decide whether dynamic tensor graphs select precompiled kernels or may compile new ones. If the latter, document the optional runtime compiler, startup/cache costs, deployment requirements, and effect on performance claims. Scope the single-binary/no-interpreter promise to programs without optional foreign runtimes.

### S10 — P1: Floating-point semantics and optimization promises disagree

**Sources:** [§14.4–14.5](spec/14-numerics-and-ai.md), [§25.9](spec/25-semantics.md), [§28.9](spec/28-collections-and-streams.md).

Chapter 14 describes float `Eq` and `Ord` as IEEE comparisons with a separate total order. Chapter 25 instead gives `Eq` normalized NaN equality and `Ord` total ordering, while retaining IEEE `==`. This conflicts with the general rule that `==` dispatches through `Eq`.

Strict left-to-right floating-point accumulation also needs reconciliation with promised vectorized reductions. Parallel pipelines choose chunking from observed cost but claim reproducible sums on the same machine; fixed-machine execution does not itself fix that chunking.

**Recommendation:** specify operator equality, collection-key equality, ordering, signed zero and NaN separately. State precisely which reductions may reassociate, when `@FastMath` is required, and how reproducible parallel reduction fixes its execution tree.

### S11 — P1: Destruction and cycle handling need one consistent policy

**Sources:** [§§10.4–10.7](spec/10-memory.md), [Q5](spec/open-questions.md), [§25.5](spec/25-semantics.md), [§21.4](spec/21-implementation.md).

Q5 requires native shared objects to be acyclic or use weak references, checked by the compiler. Chapter 10 instead lists unbroken shared cycles as possible leaks. The actual enforcement algorithm and the boundary with migrated compatibility objects are unspecified.

Chapter 25 releases locals at scope exit, while chapter 21 inserts drops at last use. For `Closeable`, choosing between those points can change observable behaviour. Cleanup can also call ordinary code, but behaviour when `close()` fails during another failure, blocks indefinitely, or is called repeatedly is not fully defined.

**Recommendation:** settle the accepted shared-graph rules and specify observable destruction timing. Restrict last-use optimization when it changes effects. Define cleanup-failure precedence, idempotency, and cancellation handling.

### S12 — P1: Validation does not yet justify “trust the type”

**Sources:** [§2.4](spec/02-types.md), [field guards, §4.4](spec/04-type-members.md), [§24.1](spec/24-conveniences.md).

Validated values have mutable fields when held in a `var`. The specification says a validated `Email` can be trusted after construction but does not require the annotation to run on subsequent field mutation. Cross-field constraints make this more difficult: updating two valid fields one at a time may temporarily violate the invariant.

**Recommendation:** define whether constraints apply only during construction or throughout the value's lifetime. If lifetime invariants are intended, specify setters, `copy`, `inout`, checked updates, and how multi-field updates commit atomically. Include a mutation example that must be rejected or fail.

### S13 — P2: Migration validation needs a narrower, measurable acceptance contract

**Sources:** [§§16.1–16.4, 16.7, 16.10](spec/16-migration.md), [§19.12](spec/19-testing.md).

The pipeline's deterministic translation, compatibility fallback, source maps and before/after reporting are good choices. However, passing translated tests cannot establish equivalence for untested inputs, and translating both application and tests can reproduce the same error on both sides. Profiling cannot establish all possible dynamic types. Calling Rust migration “the most mechanical” also understates the semantic decisions listed in its own mapping table.

**Recommendation:** report observed equivalence, test coverage, unsupported constructs, bridge use and unverified assumptions separately. Add differential tests using shared external inputs and expected observations, plus generated edge cases. Keep compatibility fallback unless a refinement is justified beyond the absence of a failing test. Define handling of side effects, time, randomness and nondeterminism during comparison.

### S14 — P2: Performance gates need reproducible definitions

**Sources:** [§§27.2, 27.9](spec/27-performance.md), [§28.11](spec/28-collections-and-streams.md), [roadmap](spec/roadmap.md).

“Fastest” and “most used” references are moving categories. Dedicated machines, repetitions and variance reporting are useful, but the spec does not define pinned reference versions, datasets, precision, hardware settings, warm/cold startup, or statistical treatment of a 2% regression. The hardware list does not cover every declared tier-1 native architecture.

The collection cost table also needs copy-on-write qualifications: a mutation after taking a snapshot can copy the buffer even when the ordinary unique-buffer operation is amortized O(1). SIMD tail masking is mentioned without defining what happens to inactive lanes for each operation and reduction.

**Recommendation:** attach a versioned benchmark manifest to each gate, with units, workload, target coverage, baseline, tolerance and exception policy. Separate semantic correctness from performance acceptance. State unique/shared-buffer costs and define SIMD tail semantics before treating these as normative guarantees.

### S15 — P2: Roadmap, target tiers and feature phases disagree

**Sources:** [§15.1](spec/15-interop.md), [§21.10](spec/21-implementation.md), [§23.2](spec/23-targets-and-execution.md), [SPEC exclusions](SPEC.md), [roadmap](spec/roadmap.md).

Examples of drift:

| Topic | Conflicting statements |
|---|---|
| Tier 1 | Chapter 21 lists three native targets; chapter 23 also includes macOS x64, Windows x64/arm64 and both WebAssembly targets |
| Python interop | Phase 1 in chapter 15; Phase 2 in the roadmap |
| Rust/Java interop | Phase 3 in chapter 15; Phase 4 in the roadmap, despite Java being the first migration source |
| C++ subset | After 1.0 in chapter 15 and the SPEC exclusions; Phase 5/1.0 in the roadmap |
| JavaScript interop | After 1.0 in chapter 15; required by the Phase 4 browser target |

**Recommendation:** maintain one feature-by-phase and target-by-phase matrix and link to it. Clarify which Java bridge capabilities must exist for the Phase 3 migration demo. Treat schedule estimates as hypotheses tied to demonstrated milestones; locking a design does not eliminate implementation uncertainty.

## Further clarifications to track

These are smaller than the findings above but should be recorded before the corresponding APIs are stabilized.

| Area | Comment | Source |
|---|---|---|
| Annotation expansion | Specify registry discovery/order, wrapper nesting and type-checking order. Generated implementations may be needed before the initial type check shown in the compiler pipeline. | §§13.6, 21.1 |
| Numeric conversions | The decision log permits rounded float conversion, while §2.2 says losing a value fails. Move the final policy into the normative chapters. | §2.2; decision log |
| Nested nullability | Define construction and matching of the distinct absent states in `T??`, including `Iterator<T?>` end-of-stream. | §§2.9, 2.14 |
| Literal/example consistency | `check(cond, field = "x", "message")` violates the positional-before-named rule; the Rust mapping mentions `if let`, while Dovy uses `is` patterns. | §§3.4, 9.6, 16.5, 24.1 |
| Diagnostics | An unreachable match arm is a warning in §8.2 but an error for enums in §18.4. Explicitly document that distinction if intentional. | §§8.2, 18.4 |
| Loading failures | Define how a lazy library call with an infallible signature reports `LoadError` without silently changing the API when linking mode changes. | §23.9 |
| Stable plugins | A version number is not yet a boundary ABI: specify ownership, allocators, callbacks, wire/layout encoding, default-method evolution and unloading with outstanding work. | §23.9 |
| Build reproducibility | Include `env`/`embed` inputs, target/profile/CPU, SDKs and system libraries in the reproducibility contract and cache key. The current three-input slogan omits them. | §§12.11, 13.4, 23.4 |
| Scope of collections claims | “Every standard collection is a value” needs an explicit exception for the shared-object family in §28.4. | §§28.1, 28.4 |
| Cryptography/platform claims | Track a supported-library-version/algorithm/target matrix and evidence for validation claims before publication. This review has not independently checked those external claims. | §17.8 |
| Documentation maintenance | Fix stale section anchors, for example chapter 8 links deterministic cleanup to §9.5 instead of §9.7. | §8.5 |

## Suggested order of work

1. Correct the README status and establish the implemented/partial/planned matrix.
2. Reconcile grammar, inference, value/trait mutation, stream errors and concurrency rules; attach a small conformance case to each decision.
3. Turn the README service into a complete, checked example with an explicit sharing model.
4. Specify lifetime contracts for cleanup, foreign buffers and plugin boundaries.
5. Reconcile phase/target tables and define reproducible benchmark gates.
6. Validate the migration proposition on a deliberately narrow application with externally checked behaviour before broadening framework coverage.

The strongest next milestone is a small, internally consistent subset whose documentation examples and conformance cases agree. The longer-term ambition can remain intact while the documents clearly distinguish settled semantics, implementation status and performance hypotheses.
