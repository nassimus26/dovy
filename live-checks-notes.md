# `@Live` (spec 33.2): where the work stands

Remove this file before the work lands on `main`. Based on `main` at 56c3434b.

## Waits for chapter 32

Nothing. 33.2 needs no fact about values: it is a walk over each function body,
like the one of `@MustConsume` (10.14).

## Done (Rust compiler, compiles with `cargo check -p dovy_hir`, never run on a program)

- `crates/dovy_hir/src/finished.rs`: the whole check. `check` gives the error and
  refuses `@Live` where nothing can finish the object; `lint` gives the warning
  `maybe-finished`, silenced by `@Suppress("maybe-finished")` on the function or
  its type.
- `prelude.dovy`: `pub annotation Live on Function`.
- `costs.rs`: `no_copy` now calls `held_to` and `held_from`, shared with the new
  pass (functions marked, and those that implement or replace one).
- `annotations.rs`: `Hir::lint_suppressed(func, lint)`, used by `deprecations` too.
- `lib.rs`: `finished::check` after `consume::check`; `finished::lint` after both
  calls of `annotations::deprecations`.

## Choices made

- A call that returns `Unit` finishes the object wherever it is evaluated, also as
  the last expression of a block (`if flag { file.close() }`).
- `@Live` and `@Consumes` on a trait or `open` method hold for what implements or
  replaces it.
- A binding (`let`, pattern, loop variable) starts its name again on each turn.
- A finish in a first pass through a loop and a renewal in the body make the call
  at the top a warning, not an error: not every path that arrives is finished.
- The trait `Finish` of 9.7 is not in the prelude yet. Until it is, a `finish()`
  of the standard library counts by being marked `@Consumes`. When `Finish` is
  added, mark its `finish` `@Consumes` and no other code is needed.

## Left

1. Run the Rust pass on programs. To test: `close()`, `@Consumes` with `Unit` and
   with `?`, a matched `Result` (accepted), `?.close()` (accepted), reassignment,
   `inout`, lambdas, labelled `break` and `continue`, `for` and `while`, a class
   whose trait extends `Closeable` (is it seen by `can_finish`?), narrowed
   nullable names, generic `T: Closeable`, `any Closeable`.
2. The same in Dovy: a new `compiler/src/check/finished.dovy`, called from
   `finish.dovy` (after `mustConsume`) and `warnings.dovy` (after `deprecations`);
   `suppressed` there takes only "deprecation" and needs the lint's name;
   `noCopy`'s closure over implementations in `costs.dovy` can be shared. Messages,
   order and ranges must match the Rust ones (`selfhost` tests).
3. Decide whether `Live` and `Consumes` join the annotations a composed one may
   list (`annotations.rs` and `BROUGHT` in `compiler/src/hir/annotations.dovy`).
   Neither is there now.
4. Mark the standard library: read and write methods of `fs.File` (its `finish` is
   `@Consumes`; `sync` too needs an open file), `net` streams and sockets, `tls`,
   HTTP streams, WebSocket, transactions. Mark only methods that fail on a finished
   object: `fs.File.finish` works twice, so it is not `@Live`. Check that no
   warning comes from the standard library's own code.
5. Conformance programs `tests/conformance/errors/live*.dovy` and
   `run/live*.dovy`, a test of the warning (`crates/dovy_cli/tests/warnings`),
   then `DOVY_BLESS=1` for `INVENTORY.md`, and `crates/dovy_cli/tests/stable-api.txt`.
6. Docs: the status lines of chapter 33 and `spec/short/33-*`, 9.7, 10.14, the
   lints of 18.4, `spec/roadmap.md` (its row says "a local that nothing else
   holds", which 33.2 does not require), `docs/02-memory-model.md`,
   `docs/ai/dovy-essentials.md`, `SPEC.md`, the generated site pages, `HANDOFF.md`.
7. The full suites, then merge as `CLAUDE.md` says.

The lint `check-then-act` (33.3) is separate work and not part of this.
