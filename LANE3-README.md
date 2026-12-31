# Lane 3: values in lists

**Draft: the full test suites and the final measurements are still running.**

Branch `lane3-list-values`, on top of `perf-base` (5e66db811).

## In short

- `cd`, with its source unchanged, took 6% less time in a first run (812 to 765 ms, median of 21 runs, noisy machine). It is still behind C and Rust. The final figures are pending.
- Three ways of writing a field of a value in a list still copied the whole value. They no longer do, and take a fifth to a tenth of the time.
- On `perf-base`, the plain form `xs[i].f = v` already wrote only the field. Copies are not what holds `cd` back.

## What changed

1. **A field is written where it is, in more forms** (`lower/element.rs`, `lower/element.dovy`):
   - an element of a row: `rows[i][j].seen += 1`;
   - several fields of one element: `var c = cells[i]`, `c.place += c.speed * dt`, `c.seen = i`, `cells[i] = c`;
   - a value made on the spot, `cells[i].at = At(x, y)`, or given by a function that cannot reach the list.
2. **LLVM is told that the storage a `mut fun` or an `inout` parameter changes can be read during the whole call** (`param_text` in `dovy_codegen_llvm`, `paramText` in `compiler/src/codegen/function.dovy`). A loop then reads the lists of `self` once, before it starts. This is what makes `cd` faster: the search in its tree read three list addresses again at every step.

Both are in both compilers. No check was removed, `std` and the benchmark programs were not touched, and there is no new `unsafe`.

## Figures

Pending: not measured or not finished yet.

Pending: not measured or not finished yet.

## Other benchmark programs

All 69 programs of `bench/manifest.toml` and `bench/whole.toml` were built with both compilers. The machine code of 53 is byte for byte the same. The other 16 were timed, and their output is the same:

Pending: not measured or not finished yet.

## Tests

Pending: not measured or not finished yet.

## What `cd` still loses, and why

Pending: not measured or not finished yet.

## Tried and not kept

**Keeping a branch in a search along links.** In `at = if before then nodes[at].left else nodes[at].right`, LLVM merges the two reads into one with a computed address when both fields are in one list. Each step then waits for the one before. A rule that keeps the branch took the `cd` program written with a plain `List<Node>` from 905 to 681 ms (7 runs). It was left out for two reasons:

- searches for random keys got slower at every size tried: 12% with 30 nodes, 15% with 1,000, 13% with 30,000, 11% with 1,000,000;
- it changes nothing in `cd` as it is written, which keeps each field in a list of its own (`@Soa`), where the branch stays by itself.

It is a choice for the owner: it favours keys that come in a pattern over keys that come at random.

## What is left

Pending: not measured or not finished yet.
