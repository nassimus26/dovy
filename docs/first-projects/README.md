# First projects

[Back to the index](../../SPEC.md) · [Roadmap](../../spec/roadmap.md)

Two projects are planned as the first real software written in Dovy. The database is Dovy's first proof of concept and is the first step of the roadmap's Phase 5, the proofs of concept; genta is the real-world test of another of its steps, Dovy-AI. These designs exist now so that the work on the compiler, runtime and standard library knows which features those projects lean on hardest, and so that gaps in the specification are found before the code is written, not after.

| Project | What it proves | Design |
|---|---|---|
| **A sharded multi-model database**: relational, documents, vectors and geospatial data in one engine across many nodes | Dovy's systems half: memory, I/O, SIMD, lock proofs, the cluster runtime, correctness under failure | [01-sharded-database.md](01-sharded-database.md) |
| **genta in Dovy**: an advanced multi-task PyTorch project, rewritten to run faster | Dovy's AI half: Python interop, native tensors, MLIR, `@Kernel`, automatic differentiation, training across machines | [02-genta-rewrite.md](02-genta-rewrite.md) |

The database is the flagship: it is the more convincing showcase, and it is the reference workload for the cluster runtime of [chapter 29](../../spec/29-distributed-execution.md). genta gives the AI stack a measured before-and-after on real code.

## When each project starts

"Ready" means the roadmap phase a stage depends on is done, with its conformance tests and benchmark gates passing. The database's first two milestones are Dovy-DB, step 5.1 of Phase 5, itself.

| Project stage | Starts after | Because it needs |
|---|---|---|
| Database D1: one node | Phase 2 (it is Phase 5) | LLVM release builds, `Simd`, `io_uring`, the standard library for services, the PostgreSQL driver to test against |
| Database D2: sharded and replicated | Phase 5's cluster runtime and consensus (it is Phase 5) | The cluster runtime: membership, `Remote<T>`, cluster channels, `test.cluster`; Raft per range and transactions across ranges |
| Database D3: complete | Phase 8 | Distributed pipelines for analytics; GPU index builds after Phase 5 |
| genta Stage 1: Dovy around PyTorch | Phase 2 | Python interop and DLPack |
| genta Stage 2: native inference and kernels | Phase 5 (Dovy-AI is a step of it) | The MLIR backend, native tensors, `@Kernel`, migration from Python |
| genta Stage 3: native training | Phase 5 (Dovy-AI is a step of it); training across machines after Phase 8 | Automatic differentiation, the `ml` package, training across machines |

## What they ask of the roadmap

Phase 5, the proofs of concept, holds both the database and the AI stack as steps; the rest:

- **Phase 1** stays as it is. Every remaining step (packages, `dovy test`, `dovy fmt`, annotations and compile-time evaluation, C interop, the rest of the core language) is needed by both projects from their first day.
- **Phase 2** is where both projects first start, so its standard library includes gaps G1 to G5 below: half-precision numbers, durable file I/O, zero-copy views, optimistic reads and memory budgets. Each is small next to the phase and is listed in the step it belongs to (G1 with `Simd` in step 2, G2 to G5 with the library core in step 3).
- **Phase 5** builds the cluster runtime and replicated state with consensus (G6 to G9, G11) together with the database, which is their acceptance workload.
- **Phase 5** builds differentiation with per-task gradients (G10), with the rest of Dovy-AI.

## Gaps found, now in the specification

Each gap was something one of the projects needs that the specification did not say. Each has been added to the specification with the recommended option, logged in [decisions.md](../../spec/decisions.md) on 2026-12-08, and the roadmap items that build them name them.

### G1. Half-precision and 8-bit number types

[14.4](../../spec/14-numerics-and-ai.md#144-numeric-types) lists `f32` and `f64` only. Vector search and mixed-precision training both need `f16` and `bf16`, and current training needs 8-bit floats.
**Decided:** `f16` and `bf16` built in, as storage and arithmetic types (arithmetic widens to `f32` where the hardware has no native support), valid as `Simd` lanes and transferable; `f8e4m3` and `f8e5m2` in `tensor` as storage types for tensors and kernels. In the specification: 14.4, 25.9, 27.5 and 29.3.

### G2. Durable file I/O

[11.11](../../spec/11-concurrency.md#1111-blocking-the-thread) runs file reads on a pool of I/O threads, and `fs` has no durability operations. A write-ahead log needs positional reads and writes, `sync` and `syncData` (fsync and fdatasync), syncing a directory after a rename, preallocation, and direct I/O with aligned buffers.
**Decided:** those operations on `fs.File`, and files submitted through `io_uring` on Linux where the kernel supports it, with the thread pool as the fallback on every other system. In the specification: 11.11, 17, 21.7 and 27.10.

### G3. Zero-copy views of plain data

A database reads fixed-layout headers out of pages, and a data loader reads records out of files. The `value` types whose fields are all fixed-size numbers already have a canonical byte layout ([29.3](../../spec/29-distributed-execution.md#293-what-may-cross-machines)).
**Decided:** `bytes.view<T>(at = offset)` and `bytes.viewList<T>(...)` for exactly those types, with length and alignment checked once, reading in place without a copy. No pointer casts and no unsafe code. In the specification: 17 and 29.3.

### G4. Optimistic reads

Read-mostly structures (index pages, routing tables) are read without a lock and validated by a version, as a sequence lock does.
**Decided:** `sync.SeqLock<T>` for `value` types: a reader copies the value and retries if a writer was active, so a torn copy is never observed and safe code stays free of data races. In the specification: 28.4.

### G5. Memory budgets and large buffers

A database must bound its cache and its query memory; a trainer must bound host staging buffers.
**Decided:** `memory.Budget`, a counter of reserved bytes that allocations for a cache or a query are charged to and that refuses past its limit, with metrics; and aligned and huge-page `Bytes` allocation. In the specification: 10.10 and 21.7.

### G6. Consensus at database scale

[29.9](../../spec/29-distributed-execution.md#299-agreement-leases-leaders-and-replicated-state) describes one replicated state per name.
**Decided:** `cluster.consensus` also supports many thousands of groups per node with shared heartbeats, a `LogStore` trait so that the log lives in the program's own storage, snapshots streamed to new replicas, membership changes, and leader leases for local reads. The simple form stays as it is. In the specification: 29.9.

### G7. Custom placement for sharded objects

`cluster.sharded` ([29.5](../../spec/29-distributed-execution.md#295-remote-objects)) places by consistent hashing.
**Decided:** a `Placement` trait that a program can supply, with range partitioning, splitting, merging and moving by load, and a hand-over protocol so that calls during a move are routed correctly. Consistent hashing remains the default. In the specification: 29.5.

### G8. Simulated storage in tests

`test.cluster` simulates the network and the clock ([29.11](../../spec/29-distributed-execution.md#2911-observability-debugging-and-testing)), not disks.
**Decided:** a simulated file system in `test.cluster` and in single-node tests, with fault policies: torn writes, loss of data written but not synced at a crash, read errors, a full disk and slow devices, all replayed from the seed. In the specification: 19.9 and 29.11.

### G9. Horizontal fusion and captured launches

[27.6](../../spec/27-performance.md#276-tensors) fuses chains of operations. Multi-task models also run many small independent operations per step.
**Decided:** the MLIR backend also fuses independent operations of the same kind (one head per task) into one kernel, and `gpu` can capture a step into a launch graph replayed with one call, like CUDA graphs. In the specification: 27.6 and 27.7.

### G10. Reusable pullbacks and per-task gradients

Gradient surgery and GradNorm need the gradient of each task's loss over the shared layers from one forward pass.
**Decided:** `vjp` returns a pullback that can be called several times without recomputing the forward pass, and `math.diff.jacobian` of a list of losses with respect to chosen parameters. In the specification: 27.8.

### G11. Ragged tensors

Tasks batch inputs of different lengths. Padding wastes compute; dynamic shapes alone do not describe a batch of sequences of different lengths.
**Decided:** `RaggedTensor<T>` in `tensor`, with offsets per row, accepted by fused operations and attention. In the specification: 14.7 and 27.6.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the documentation.
