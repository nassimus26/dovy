# Handoff: how this project is run, and where every lane stands

This file is for the next Claude account or session that picks the project
up. Read it together with [CLAUDE.md](CLAUDE.md). It sums up what earlier sessions
knew from outside the repository: the owner's standing rules, the lanes that
were running, what each one has left, and how the site and releases go out.
State as of 2026-12-14 (toolchain downloads: 2026-12-22).

## The owner's standing rules

These come from Nassim MOUALEK (GitHub `nassimus26`), and they hold for every session.

- **Never stop, never ask.** When a choice comes up, take the recommended
  option, note it in the commit or the lane's notes, and keep working. If you
  hit a usage limit, resume once it resets. If you can, schedule the resume.
- **Merge to main yourself.** Do it as soon as the tests that cover the
  change pass: fetch, merge `origin/main` into your branch (merge, never
  rebase), test, then `git push origin HEAD:main`. Never force-push. See
  [CLAUDE.md](CLAUDE.md). If a tool's permission check still blocks the
  push, say so and keep working on the next thing.
- **Commits** carry no Claude co-author line. Author:
  `Nassim MOUALEK <12020542+nassimus26@users.noreply.github.com>`.
- **Batch pushes.** The repository is on a free GitHub plan, so CI minutes
  and runners are scarce: 20 concurrent jobs, 5 macOS, and runs queue for hours.
- **Run the conformance suite in the session's container, not GitHub CI.**
  Run the selfhost tests plus the conformance programs that the change
  touches locally, then merge. Main runs the full CI, and it is fixed forward.
- **After visible or significant progress, update the roadmap figures** in
  `spec/roadmap.md` ("Implementation status"), `README.md` and
  `site/index.html`, then redeploy dovy.cc (see below). The phase summaries
  in the README table and on dovy.cc ("Where it stands") stay to 1 or 2
  short sentences. Lanes change only the percentages there, and the detail
  goes in the status rows of `spec/roadmap.md`.
- **Add what the language is missing, without asking.** When something
  should be in the language and isn't, extend the spec, implement it in both
  compilers (Rust `crates/` and Dovy `compiler/`), and update the docs,
  examples, tutorials and `docs/ai/dovy-essentials.md`.
- **Production standard, without being told the obvious.** Anticipate what
  the domain requires. For distributed systems that means rebalancing when
  a node joins or is lost, failover, replication, upgrades, security,
  observability and failure tests. Build it once in `std/cluster`, so that
  Dovy-DB, Dovy-Cache and Dovy-Broker share it. (Dovy-Broker was named
  Dovy-Stream before 0.6; the history below keeps the old name.)
- **At most 6 lanes at once** (the token cost). Each lane is one session on
  its own branch, `claude/<topic>`.
- **Priority:** Phase 4, the compiler written in Dovy, comes before
  everything else. Dovy-Cache and Dovy-Stream
  (steps of Phase 5, the Ecosystem) wait for it.
- Cartocrypt is a separate product and not part of this repository.

- **The site, the README and the spec are for a reader learning Dovy** (owner,
  2026-12-27). No history of how the design was made or reviewed, no process
  notes, and no mention of the AI tools used. That holds for the text of the
  spec, `spec/roadmap.md` and `spec/decisions.md` too. The decision log and the
  detailed roadmap are not pages of the site (`work_page` in
  `crates/dovy_cli/tests/tutorials.rs`).

## Release 0.5.6 (30 December 2026)

- Released from `main` c8be7af20, with 23 downloads. It is 0.5.5 with repairs of Dovy-DB (values of different types, savepoints, full
  disks, restarts under load), Dovy-Stream (full disks) and the script host (`host.copy`). The 0.6.0 code needs these repairs too.
- No language package got a new number. `postgres` and `mysql` 0.2.1 still wait for the owner's yes.
- The steps are those of 0.5.5, below. `editors/release-intellij.sh` also publishes to the JetBrains Marketplace when the Keychain has
  the token. For 0.5.6 only `gradlew buildPlugin` ran, and the zip was attached by hand: the plugin's page there needs the owner's look first.
- Probes started one after the other on the same branch cancel each other, unless `ci.yml` there gives each run a group of its own.

Left for later:

- Scripts: `ScriptFolder.copy(host = other)` on a watched folder shares the loaded scripts with the first folder.
- Dovy-DB: a cluster's node whose disk returns errors (not a full one) may try again and again. It should end with a message.
- Dovy-DB: column tables written up to 0.5.5 can miss a row that holds NaN in a search for NaN or for numbers above a value.

## Release 0.5.5 (29 December 2026)

- Released from `main` ec70b7761, with 23 downloads. No language package got a new number. `postgres` and `mysql` 0.2.1 wait for the
  owner's yes.
- **Create a release with `--latest=false`.** As "latest" without files it breaks the default install command: that happened for
  4 minutes. Once all 23 files are there and `SHA256SUMS` names the 22 others: `gh release edit vX.Y.Z --latest`. Not a draft: a draft
  does not start `release.yml`. Then `bump.yml` and `publish.yml`, since both read "latest".
- In zsh, write `"${SHA}:release/notes.md"`: without the braces `:r` is a modifier, and the file comes out empty.
- A push to `main` that touches `hosting/serve/`, `std/script/` or `site/run-snippets-full.json` starts `pilot-serve.yml`, which uploads
  to dovy.cc. `[skip ci]` in the head commit prevents it.

Left for 0.6.0:

- `dovyc` orders the local slots of `Simd.loadPtr` otherwise than `dovy` (15 variants in `db/bench`, seen with `DOVY_SELFHOST_ALL=1`).
- The tests of Dovy-Stream and Dovy-Cache are in no part of CI, and the Kafka tests are skipped where librdkafka is missing.
- `std/cluster/cluster.dovy`: `merge` never takes a node back that it once called lost (Dovy-Stream's simulation, seed 6).
- `simChaos(7) == one` failed once: the simulation may not be fully repeatable.
- Dovy-DB: after network cuts, nodes can refuse new connections for a minute, rarely longer. A stopped task can wait for ever on
  `syncer.done` in `abandon()` and `joinSync` (seen in the code only).
- Windows: `File.append` can't be locked (`crates/dovy_runtime/src/fs.rs`). It also concerns `compiler/src/driver/cachelock.dovy` and
  `compiler/src/dbcmd.dovy`.
- Scripts: `contains` and `distinct` are slower than in 0.5.4; the interpreter's time check should call `checkCancelled()`; on a web page
  the stack is 1 MB.
- Weak tests: `db` `logsync_test.dovy` (`assert seen > 0` depends on timing); `stream/broker/src/admin_test.dovy` names its folders by the
  clock alone, and two tests can share one on a Mac.

## Release 0.5.4 (29 December 2026)

- Released from `main` 6424a095, with 23 downloads. Packages in dovy-index: `migrate`, `postgres`, `mysql`, `sqlite` 0.2.0;
  `mongo`, `kafka`, `xgboost` 0.1.1; `ui` and its windows 0.3.0 (`tools/release/ui_packages.py`); `kv`, `vector`, `geo`, `graph`,
  `timeseries`, `mcp` 0.1.0. An entry of the index is never changed: publish a new version. `migrate` goes before the drivers that need it.
- After a release, start `bump.yml` (homebrew-dovy) and `publish.yml` (dovy-packages) by hand: their hourly schedule runs every few hours only.
- GitHub often has no free Arm Mac and drops the job ("not acquired by Runner"): `gh run rerun RUN --failed` does that part again.
- homebrew-dovy's test on an Intel Mac fails before it reaches Dovy: `brew style` builds shellcheck from source there. Run `brew style` and
  `brew audit` on Linux only, then the Intel test says something.
- Uploads to dovy.cc from GitHub need the repository variable `OVH_HOST_KEY` (`tools/site/ovh_host_key.sh`): another key stops the job before
  the password is sent.
- JetBrains Marketplace: the plugin was not published there; it is attached to the release.

## The design rule every lane applies (27 Dec)

The owner's positioning is **power without unnecessary complexity**. A
feature enters the language, the standard library or a tool only if it
passes all seven principles, stated in full in
[SPEC.md, "Design rules"](SPEC.md#design-rules):

1. **Readability**: understood where it is used.
2. **Writability**: the author writes only what the compiler cannot find out.
3. **Understandability**: behaviour predictable from the code around it.
4. **Safety**: fails at compile time or at a stated point, never silently.
5. **Performance**: free where unused, visible and removable where used.
6. **Consistency**: reuses rules the developer already knows.
7. **Verifiability**: a promise the compiler, a test or a report can check.

One rule governs the seven: every increase in the complexity of the
language must remove more complexity from the programs written in it.
Safety is not traded in a decision entry: a promise a build cannot
substantiate is a check, an error or a stated limit.

Before adding anything, say in the decision log (`spec/decisions.md`) how
it passes, and what was traded if it gains on one by losing on another.
Refused and not to be reopened without the owner: lifetime annotations,
macros that rewrite syntax, laziness by default, a second way to do what
the language already does.

The agreed additions and their order are in `spec/roadmap.md`, "In 0.6:
the design of the language": facts about values (chapter 32, lane
`claude/lang-facts-9788cb`), effects in function types, `@NoCount` (planned as `@Owned`, 10.15; built in both compilers: `lower/borrow` and `mir/moved` make the loans and the moves, `mir/effects` proves), a
machine-checked core, and traits over type constructors as considered, not
planned. What exists today about facts, by compiler, is in spec 32.16.
Named facts (13.6: `fact`, `T[f]`, `@Gives`) are in `named.rs` and `check/named.rs` of
`dovy_hir`, `hir/named.dovy` and `check/named.dovy` of the other compiler: a tree `Tags`
beside each type, found when asked for, checked once the body is whole. Nothing
is left of the rules of 13.6 (`target.gives`, `@WhenMissing` and `dovy audit` included); `dovy audit`
does not look at vulnerabilities, `unsafe` or foreign code yet.
What chapter 32 holds to: no contract is trusted in release builds, a value of a
type with a condition meets it at every moment (changes in place proved
or refused), the compiler adds no pass over a collection, function
values check their `requires` on entry, and the proof procedure is fixed
step by step. Its one rule: a fact holds only while the value in use is the value that was
checked (no facts on thread-safe collections, on classes, or from the
annotations of 24.1; changes in place only through callees that cannot
fail or park). The decision log has one row for each. Further changes to the chapter should come from
implementation problems, counterexamples or measured costs.
The lint `known-condition` (32.13: `tested.rs` and `check/flow/tested.rs` of
`dovy_hir`, `check/tested.dovy`) reports tests whose answer the facts give,
in builds and in editors. It asks the same proof as the conditions do, so a new
kind of fact reaches it with no more work. `check/flow/near.rs` and
`check/near.dovy` choose the names worth following when a body has nothing else
to prove; a new source of facts about a name says so there too. The quick fix, the
clean-up of a whole file and `dovy fix` remove such tests (`lsp/known.rs` of
`dovy_cli`, `lsp_known.dovy`). A test the lint finds is in no build, dev builds
included (32.10): `Body.settled` and `Body.never_taken`, read by
`lower/settled.rs` of `dovy_mir` and `lower/settled.dovy`.
Chapter 33 (costs and `@NoCopy`, `@Live`, the check-then-act lint, recorded
runs, compatibility checking) is a frozen design;
`check-then-act` (33.3: `lints.rs`, `lints.dovy`), `dovy check --compatibility`
(33.5: `compat.rs` of `dovy_cli`, `driver/compat.dovy`, over the lines
`dovy check --summaries` prints, with the questions `probes.rs` and `driver/probes.dovy`
add to each version about the values a caller holds; contracts in `contracts/compat.rs` of `dovy_hir` and
`hir/implied.dovy`, with the cases of `tests/facts/contracts.txt`), `@NoCopy` and `dovy check --costs` (33.1: `costs.rs` and `costs_report.rs` of
`dovy_hir`, `costs.dovy` and `costsreport.dovy` of `compiler/src/check`),
`@Live` with the lint `maybe-finished` (33.2: `finished.rs` of `dovy_hir`,
`finished.dovy` of `compiler/src/check`) and recorded runs (33.4) are built, and its 24
cases are the conformance programs to write as the rest is.
Chapter 34 (effects in function types) is built in both compilers.
`crates/dovy_hir/src/marks.rs` and `compiler/src/check/marks.dovy` prove
`@NoSuspend` on the checked program; `effects.rs` of `dovy_mir` and
`effects.dovy` of `compiler/src/mir` prove `@NoAlloc` and `@NoFail` on the
lowered one, from what `lower/marks.rs` and `lower/marks.dovy` note of the
types of function values and of the methods called through a table
(`Function::marks`, which no backend reads). `dovy check --effects` joins the
two (`complete_report`). `handed.rs` and `handed.dovy` give the lock proof of
11.6 the function values a call hands to a function that calls them. Nothing
is left of the design.
A lambda given to a locked method counts under its lock only when the method may
call it (`Pass::called`, `LockPass.called`); `Step::Value` opens what is given to
a function value not known. One gap is left: a parameter put in a list whose
elements the method gives to another function value (`[f].forEach(h)`) is not
followed, since a rule by type would refuse the methods that only keep it.
Spec 11.6 says so. A check at run time would cost each locked call a count, in both
runtimes, and need to know which methods may wait (`@ParksLocked`, the generic
classes of `std`): not worth it for a lock held longer, which breaks nothing.
Calls that are not written (`show()`, a `lazy let`, `close()` of what is let
go of) are found on the lowered program: `Effect::Park` in both `effects`
files, for `@NoSuspend` and for locks (`under_locks`), beside the proof on the
checked program, which keeps its messages. `letgo.rs` and `letgo.dovy` say
which releases may end an object: not one of a reference something else holds,
nor of what a method takes out of a field and gives back. `held.rs`
and `held.dovy` find those that are safe because the function holds another
reference still, as in a swap by hand, and name the local that then ends the
object instead. Locks of the
prelude's own classes and of the generic classes of `std` are not reported on.
A real wait under a lock is marked `@ParksLocked`; closing a socket is
`__fsNow`, which never counts as waiting. A trait's method called on a type
parameter is left to that proof too (`Pass::bound`, `LockPass.bound`): the
checked program would count every type's method. The checked program's
lock-order graph is handed to the lowered one (`Hir.locks`, `LocksFound`), and
`lockorder.rs` / `lockorder.dovy` add the edges of these calls and report the
cycles that need one. They read the program a third time (`Effect::Lock`): what
is promised not to park takes locks all the same. A lock is known by whose it
is (`Whose`: a parameter or local of a function, any object, one that is let go
of), so two objects of one class are a cycle and the same one is not. A lambda
known only by its type says nothing of two objects of one class, unless a call
of the function made it (`Origins`): else every `() -> Unit` of the program
would count. `Under` is the parameters a function runs under locks, `locked`'s
third included (`Marks.both`). `locked(a, b)` of two classes takes them in the
order `Order::choose` finds in the whole graph (`dovy_rt_monitor_enter_order`,
put in place by `settle` once the proof is done); by address, a program that
passed the proof could deadlock. An object of a subclass has one lock under two
names: `kin` (`Locks.kin`, `lockKin`) adds the edges of the one to the other.
A failing `close()` on release never fails the function, so
`@NoFail` rightly ignores it. What a lambda holds is followed by value in
`lambdas.rs` / `lambdas.dovy` (taking every lambda of the same type refused 49
correct programs of `run/`; this refuses none). A collection counts for every
lambda put in it (origins with a length look in the blocks too, `Ask::Stored` is
what a function puts in a parameter's), and a call of a function value for what
the lambdas it may be give back (`Origin::Made`). A lambda's own parameters are
what the calls of its type give it (`by_type`). What a function lets go of that
a caller gave it is a step of the caller; for the function's own promise or lock
it is in `Found::promised`, which callers do not see. It costs 1% to 3.4% of a
`dovyc check`.
The 15 cases for the cancellation, test-runner and replay rules, and which are
covered in full. By case number:

- **Covered.** 1, 2, 3 and 4 (a timeout nobody sees; an outer limit, and a
  `task.cancel()`, through an inner timeout; a task that had already failed):
  `run/late_cancellation` for the results, and `tests/recorded_order.rs` records
  that program on one carrier and finds each request where the case needs it. 11
  (the late timeout replayed as an operation) is in the same test. 10 (the first
  waiter cannot go on, a later one is chosen), 12 (a deadlock without a cycle,
  recorded once and last) and 15 (a wrong key): `tests/recorded_order.rs`. 13 (a
  change that comes before its turn is held back before it is made) and 14 (a
  replay in which no fiber can go on): `tests/recorded_turns.rs`.
  5 (a test that ends in its grace period stays failed), 6 (two tests past their
  own limits both stay failed) and 7 (a neighbour stopped before its limit runs
  again): `selfhost_test`'s `tests_that_never_stop_are_ended_from_outside`, in both
  test commands. 8 and 9 (`unresponsive-cancellation`: a `break` before the check
  gives no warning, a `continue` past it does): `tests/warnings/unresponsive_cancellation.dovy`,
  whose lines ending in `// warned` `tests/lints.rs` checks, with those of `check_then_act.dovy`.
- **In part.** 12 compares the whole message, which does not name the fibers yet.

The first stage of chapter 32 is on `main` in both compilers, and of the second the
facts along a body and about fields, conditions on `var`s, `inout` parameters and the
fields of values and classes, the lint `unproved-condition` (`[lints]` in `dovy.toml`), the
tests of a value, `dovy check --facts` with `--json`, and the checks a proof removes
(32.10: `Flow.needed` fills `body.proved`, which lowering reads). Programs:
`run/type_condition*`, `errors/type_condition*`, `tests/facts`. The proofs are in
`check/prove.rs` and `check/flow.rs` (`hir/prove.dovy`, `check/flow.dovy`). `dovy check`
leaves the proofs of arithmetic out (`facts_report::only_check`) unless a program says
`@NoFail`. A condition that is no set of numbers is `Cond::sums`, clauses over `it`
(`summed_cond` in `collect.rs`, `summedCond` in `hir/resolve.dovy`); one on the fields of a
value (`Subject::Fields`, `OF_FIELDS`) is read by `contracts/fields.rs` (`readConds` in
`hir/contracts.dovy`) once the fields have their types, and `assign_held` (`assignHeld`)
makes `s.lo = 9` an assignment of the whole. Not built: a condition on
the type an extension is on, in a function an annotation wraps, and a change in place of
an element, `rows[0].add(2)` on a `List<Few>`. Conditions inside a type (`List<Port>`, `Port?`,
`(Port) -> Int`) are beside it, in `Within` (`within.rs`, `hir/within.dovy`), and followed
over the checked body by `check/inside.rs` (`check/inside.dovy`), only in a program that
writes one; `check/each.rs` (`check/each.dovy`) makes the tests of a decoder.
What no message shows, the values of `@Hidden` fields and parameters, is found by
`check/secret.rs` (`check/secret.dovy`), once a body has a check left to run.
A member of the library that keeps what it is given (`send`, `emit`, `store`) asks for the
condition; the few that only compare it are listed in `LOOKS`. A route's parameters are tested
by the constructor of a type made for them (`given` in `web.rs`, `givenOf` in `web.dovy`), and
`PLAIN` (`annotations.rs`, `PASSIVE` in Dovy) lists the annotations that leave a function's
calls as they are. A change in place is proved from what the operation says of the count
(`stated.rs`, `check/stated.dovy`). Parameters and results of methods,
properties, extensions and members of traits are built: `conds::inherit` (`conds.rs`,
`inheritConds` in `hir/conds.dovy`) holds an implementation or an override to what it
stands for, and gives what the compiler writes for `by` the same conditions; a function
wrapped by an annotation hands its plain conditions to its `$body` (`asks_too`), and the
others are refused. `check/guard.rs` (`check/guard.dovy`) runs the guard of a field for the
writes that are not `=`: a tuple, `inout`, a change of a part. The copy it changes is taken
after the arguments and the right side (`copy_last`, `copyLast`), since they may change the
field. `check/guard_count.rs` (`check/guard_count.dovy`) makes no copy where the guard only
tests a count. A broken condition of a field in a decoder or in `T.checked` is noted
by `__unmet` (`check/unmet.rs`, `check/unmet.dovy`) and the constructor ends by
`__unmade`; `made` in `std/validation` catches it, and `std/json/broken.dovy` reads the
document again for the other violations. A field of
a variant, of a trait, a `lazy let` and a type an annotation builds are done: `keep_cond`
(`collect.rs`), `part_meets` (`check/pattern.rs`), `Cx::builds` for `@Builder`, whose own
code is trusted; `conds::unaliased` gives repositories and mappers the type an alias stands
for. `@Soa` refuses such a field (32.2). A form (`ui/core/src/form.dovy`) reads its value with `validation.attempted`: a lambda without parameters that ends in a constructor's
call tells everything it breaks (`tell_all` in `check/unmet.rs`, `tellAll` in
`check/unmet.dovy`). A value made in the arguments is null when it cannot be built
(`told_call`, `toldCall`), so what the others break is told too. One gap: a lambda that ends in
a variant of an enum, or a condition on a field that a trait gives, tells only the first broken
condition. Of the third stage, `requires` and
`ensures` of functions, methods and traits are built (`run/contract_*`, `errors/contract_*`,
`contracts.rs`, `check/contract.rs`, `hir/contracts.dovy`, `check/contract.dovy`); spec
32.16 lists what is left of 32.6. A clause names fields too (`Named.path`,
`ClauseName.path`): `check/flow/parts.rs` and `check/parts.dovy` hold what is known of the
fields of a value an expression gave. A clause is compared in exact integers by `__exact` and
its companions in the prelude.
A float is known by its *rank*, its bits as a signed ordinal, and is two places, one for
`<` and `<=` and the next for `>` and `>=` (32.9, rule 11; `check/flow/measured.rs`,
`check/measured.dovy`): NaN is above every rank in the first and below every one in the
second, so no test that is false for NaN proves anything of it. They are kept only in a
program that has a condition or a clause on a float. A string is known by its `byteCount`.
A check proved needless is `Body.proved` (the expressions) and the site `PROVED` in the MIR.

An argument written before the one that tells its type (25.4): `match_args` keeps it with
the type it is for, and `check/given.rs` (`check/given.dovy`) makes a literal, a branch or a
block what it is for once that type is known. A `@Repository` trait extends its parent for
real, with the parent's members written out again: a trait may do that, and
`collect.rs` forwards such a member to a part once (`run/trait_member_again.dovy`).

Recorded runs, where things are: the format and the replay in
`crates/dovy_runtime/src/record.rs`; the commands in `crates/dovy_cli/src/replay.rs`
and `compiler/src/replay.dovy`; what a program built for recording does
otherwise under `recorded_build()` (Rust) and `Program.recorded` (Dovy,
`lower/seen.dovy`). The tests are `tests/recorded_*.rs` and
`selfhost_recorded.rs`; built with `DOVY_RECORDER=/path/to/dovyc` in the
environment (with `DOVY_RUNTIME_DIR`, `DOVY_STD` and `DOVY_PRELUDE`), the first
run on the compiler written in Dovy. A new operation that takes something from
outside goes through `record::` as an input, or marks the recording. An encrypted
recording is sealed by the runtime's own ChaCha20-Poly1305 (`seal.rs`, since a
program may link no `libcrypto`) and opened in the tools by AWS-LC, so
`tests/recorded_sealed.rs` checks one against the other. A `@Hidden` setting is
read by `std/config` with the flag `SECRET` (4000) on `__fs`, which records its
digest only: a new source of settings must read with it too. The cost in
33.4 is processor time, the least of five runs on a busy Mac; the elapsed time is
still to be measured on a quiet machine.

Hidden options of the command line (33.4): the compiler lists their names in a
recorded build (`hidden_options` in `check/secret.rs`, `hiddenOptions` in
`secret.dovy`), the trace table carries them after the files as `<hidden>=name`
or `<hidden>~name`, and `record.rs` leaves the values out as it writes the
arguments. `<hidden>@root` and `<hidden>+key` tell it which options under a
configuration's root name no setting, whose values are left out too.

Hidden settings (24.3, 33.4) in `std/config`: `Key.inner` holds the paths of the
hidden fields of what a map, a list or a variant holds, `Gathered.hidden(path)`
answers for `explain`, errors and recordings, and `hide` marks a setting made of
a hidden one. `dovy check`
knows the same paths (`Prop.hidden_in`, `hiddenIn`); it does not check the names
of the keys inside a map's, a list's or a variant's values.

## Where progress is recorded

- The language evolution (step 6) is part of 0.6 (owner, 2026-12-27: "0.6
  will include the new specs"). It keeps its own figure, and the site and README
  say that the headline does not count it yet.
- The headline figure is **to 0.6, ready to use** (owner, 2026-12-26: 1.0 is too
  much to promise while nobody outside uses the stack): the units done in
  Phases 0 to 5 and 7 over 115.2, that is every phase but version 0.7 (8),
  without the migration demo. When a row's Done changes, update it with
  the overall figure in `spec/roadmap.md`, the README's "Total to 0.6" row and
  the `overall` line and the `overall-bar` width (the 0.6 figure) of
  `site/index.html` and `site/roadmap.html`.
- `spec/roadmap.md`, "Implementation status": the source of truth. It has
  one row per step, with a percentage and what is left. Overall on
  2026-12-16: about 62% (77.0 of 125.1 units; Phase 7 grew to 14.4 units with scripts in a running program, chapter 31). Phase 4 is done (100%); its quiet-machine gate run is in Phase 7's "Performance in depth" row.
  Since 2026-12-15, Phase 5 "Ecosystem" (named "Proofs of concept"
  until the rename that day) holds every product as a step (5.1 Dovy-DB, 5.2 Dovy-Cache, 5.3 Dovy-Stream,
  5.4 Dovy-AI, 5.5 Dovy-UI); the language evolution is step 6, Version 0.6: ready to use
  Phase 7, version 0.7 Phase 8, and the migration demo has no number for the moment and is not shown
  on the site or in the README (Phase 6 until 27 December: older notes below use it).
- `bench/results/HISTORY.md` and `bench/results/*.json|md` hold benchmark runs; see
  `bench/README.md`.
- `docs/ai/dovy-essentials.md`: the hand-written guide to the language for
  models, plus "write this, not that" gotchas. `site/llms.txt`,
  `site/llms-full.txt` and `.claude/skills/dovy/SKILL.md` are generated from
  it with `DOVY_BLESS=1 cargo test -p dovy_cli --test tutorials the_site_pages`.

## Lanes on 2026-12-14 and what each has left

Phase 4 is split by compiler stage. Each stage of `compiler/` (Dovy) is checked
against the Rust compiler by a selfhost test in `crates/dovy_cli/tests/selfhost*.rs`
that compares their dumps.

1. **Self-hosting and code generation** (`compiler/src/codegen`, `compiler/src/build.dovy`).
   Done: `dovyc build` compiles itself to a fixed point (gen1 = gen2 = gen3,
   in dev and release; on the 4-core Linux machine, 6.1 to 6.5 s for a dev
   build of the compiler by a release-built dovyc with no cache (with the
   checker's diagnostics; 5.1 s before them), 0.9 s from its cache, against
   9 s for the Rust compiler cold, 3.3 s warm). Import lookups go through a
   per-file index (`hir/packages.dovy`) and `ByteBuffer` copies with
   `memcpy`; `DOVY_TIMINGS=1` shows where the rest goes (lowering 1.4 s,
   native code 1.3 s, checking 0.7 s). `@AutoShard` (check/autoshard.rs) is
   ported to `compiler/src/check/autoshard.dovy`. A new std file must be
   listed in `compiler/src/driver/stdlib.dovy` in the same order as
   `crates/dovy_cli/src/stdlib.rs`, or dovyc builds miss it.
   Dev builds on x86-64 Linux use the native generator only
   (`native.dovy`, `x64.dovy`, `elfout.dovy`, `debugout.dovy`: DWARF +
   `.eh_frame`, data, entry points, and trace tables as bytes) and run no
   clang. Release builds write LLVM IR and run `clang`. The self-built compiler passes 365/365 dev
   conformance programs. Build times are published in
   `bench/results/2026-12-14-build-times-linux-x64.md`. Tests: `selfhost_llvm`
   (the fixed point and gdb are checked at the end of
   `the_dovy_compiler_builds_programs_that_run`). Manual checks: build with
   `dovyc build PATH -o OUT` with `DOVY_STD`, `DOVY_PRELUDE` and
   `DOVY_RUNTIME_DIR` set (that is a `.dovy-build` dir from `dovy build` of a
   plain program and of a crypto one). `DOVY_TIMINGS=1` prints the steps.
   Build cache (`compiler/src/codegen/cache.dovy`, in `OUTDIR/dovyc-cache`,
   `DOVY_CACHE=0` turns it off, keyed with the compiler's own bytes): an
   unchanged unit relinks its recorded objects (0.4 s for the compiler on
   the Mac, Rust warm 6.8 s); clang dev parts are shared out by symbol
   (`stableSplit`) and keyed by their functions' MIR text with data
   renumbered (`functionKeyText`, `programSkeleton` in `mir/text.dovy`),
   constants named by contents and function indices read from
   `dovy_fi_<hex>` symbols in per-part table objects, so an edit recompiles
   one part; release parts and whole objects are keyed by their IR. The
   native generators do not use per-part keys yet (whole-unit stamp only).
   Diagnostics: `dovyc build` uses lane 3's `checkUnitProgram` and
   `reported` (rendering as diag.rs); the warnings it shows are kept with
   the cache's record and shown again on an unchanged relink.
   Native Arm64 macOS dev builds (`nativea64.dovy`, `a64.dovy`,
   `machoout.dovy`): every function of the compiler native, no clang,
   fixed point byte-identical; macOS links pass `-Wl,-S` so the debug map
   naming scratch objects does not break it. `dovy bench-gate --compiler
   DOVYC` builds the benchmarks with dovyc. The whole suite passes in
   release builds by dovyc (365/366 on the Mac; `os_run` gets SIGPIPE there
   with the Rust compiler too).
   Intel Macs (26 Dec): dev builds are native too, by `native.dovy` as on
   Linux (System V), written by `machObjectX64` in `machoout.dovy` (ELF
   relocations turned into Mach-O's, addends in place, rbp frames in
   `__compact_unwind`). From an Arm Mac, `dovyc build --target macos-x64`
   with `DOVY_SYSROOT_MACOS_X64=$(xcrun --show-sdk-path)`, an Intel
   `libdovy_runtime.a` and a `DOVY_LINKER` that runs `clang -arch x86_64`
   makes programs Rosetta runs; those with `crypto` need an Intel Mac.
   Done 15 Dec (cloud thread "Finish self-hosting and Arm64 codegen"):
   - Branch relaxation in `a64.dovy` `finish`: a conditional branch past
     1 MiB becomes the inverted condition over a `b`; relocations, labels
     and rows move with it (`A64.moved`). Checked on a 60,000-line
     function (disassembly and a run under qemu). It was the macOS
     `selfhost_test` failure under `--coverage` (case wal).
   - Arm64 Linux dev builds are native: `writeElfA64` in `elfout.dovy`
     (Mach-O relocation kinds mapped to R_AARCH64_*), AAPCS64 stack
     arguments in 8-byte slots and no Darwin variadic rule (`apple` flag
     on `A64Output`), `.eh_frame` (`ehFrameA64`) and DWARF
     (`nativeDebugSections(arm = true)`). Test in the container:
     `apt install qemu-user-static gcc-aarch64-linux-gnu gdb-multiarch`,
     `rustup target add aarch64-unknown-linux-gnu`, a `dovy` built with
     `DOVY_RUNTIME_TARGETS=aarch64-unknown-linux-gnu`, then `dovyc build
     --target linux-arm64` with `DOVY_RUNTIME_DIR` = the `linux-arm64`
     dir a `dovy build --target linux-arm64` leaves, and run with
     `qemu-aarch64-static -L /usr/aarch64-linux-gnu`. The whole run/
     suite passes but the 67 programs using `crypto`/`tls` (no cross
     crypto runtime), `os_run` (qemu reports a missing program
     differently; same with the Rust compiler) and two `dyn` programs
     whose expected text includes the build's warning.
   - macOS Arm64 objects carry DWARF (`machDebugSections`: `__DWARF`
     sections, addresses relocated against `__text`) and
     `__compact_unwind` (UNWIND_ARM64_MODE_FRAME per function). Checked
     with `llvm-dwarfdump --verify`, and ld64.lld turns it into
     `__unwind_info`; not yet run on a Mac. Links still pass `-Wl,-S`, so
     lldb sees the DWARF only with `DOVY_KEEP_LLVM` (the debug map).
   - Per-part native cache (`nativeParts` in `quick.dovy`): when every
     function is native and the cache is on, native code goes in 64 parts
     by symbol, keyed by `functionKeyText` + skeleton + exports, each part's
     trace rows kept beside it (`KEY.info`); functions read their index
     from `dovy_fi_<symbol>` (`indexBySymbol`), defined in the one tables
     object. Fixed point holds; a build from cached parts is byte-identical
     to a fresh one. Computing the keys costs about as much as half the
     native code generation (the MIR text of every function): a cheaper
     key is the next win.
   - `dovyc build --explain` (report beside the executable; `dovy` puts it
     in `release/` beside `-o`, same text) and `--pgo record|PATH`
     (`profileOf`, `mergeProfiles`, `linkRecording`; needs
     `libclang-rt-18-dev` in the container).
   - Windows: `driver/msvc.dovy` finds link.exe, MSVC's and the SDK's
     libraries through vswhere and the usual folders when `VCINSTALLDIR` is
     unset (test in `driver_test.dovy` on a fake tree). Runs on the
     windows-x64 and windows-arm64 CI runners.
   - Windows native code (2026-12-15): both native generators write COFF
     (`codegen/coffout.dovy`) with .pdata/.xdata unwind tables and the
     Win64 / Arm64 Windows conventions; `selfhost_llvm`'s
     `the_dovy_compiler_builds_programs_that_run` passes on both Windows
     runners (probe: workflow_dispatch with `inputs[probe]`). Cached
     objects end in `.o` (link.exe reads an extensionless path as
     `.obj`). The runtime's x64 Windows trace walk reads native frames
     (frame register set first in the prologue) as plain frame records.
     C structs by value and variadic C calls still go to clang there.
   - LLVM's C API: `codegen/llvmc.dovy` loads libLLVM of clang's major
     version (DOVY_LIBLLVM, else llvm-config's libdir and usual dirs) and
     runs parse, default<O3> (+ loop/SLP vectorization, as clang), and
     EmitToFile, giving the module the target machine's data layout first
     (without it the code differs). Used by `buildIn` and by split builds
     (parts in parallel `async` tasks; LlvmC is a value of C function
     pointers, which are now shareable). Same machine code as clang;
     clang still runs for --explain, profiles, --cpu. DOVY_LLVM=clang
     turns it off. Calling a C-function-pointer field `f(x)` now works in
     both compilers.
   Left: the
   bench gates' timings on dovyc builds on the reference machine; a
   cheaper key for native parts (C libraries are built since 15 Dec, by
   the driver's `clib.dovy`).
   Python extension modules (`[lib] type = "python"`) are built on macOS and Linux
   (`compiler/src/driver/pyext.dovy`, test `selfhost_python`: same C code,
   the module imported from Python answers the same; checked on macOS only,
   and a dev build on x86-64 Linux, whose native objects may not be
   position-independent, is untested); not on Windows (MSVC) or cross; an
   extension module is not relinked from the build cache's record.
   Runtime bug seen there: an extension module, from either compiler,
   segfaults in `dovy_runtime::fiber::park_locked` (a worker thread) in
   about one Python run in ten on macOS; the test runs Python again then.
   `T.construct` on a type parameter works in dovyc builds again
   (`run/reflection_construct`, dev and release, 2026-12-15): the static-call
   skip of 5.2 had taken `T.construct` for a static call in both checkers.
2. **Type checking** (`compiler/src/check`, plus the language additions).
   The checker is ported; `selfhost` compares `bodies`, `evaluated` and
   problems. The language additions done on 2026-12-14 include labelled loops,
   constant patterns, `a?[i]`, float math and `**`, format specs `${x:spec}`,
   `x in c`, local functions, deferred `let`, class patterns, `...rest` in
   guards and `|` alternatives, gamma/erf and `π`/`τ`, inherited fields read by
   name in a subclass's `init`, `seq { }` types inferred from its `yield`s and
   `?`s (no final `Ok(())`), operators called by name (`v.mul<f64>(2.0)`,
   `Mul<f64>.mul(v, 2.0)`), `T? == T`, `x ??= v` (also `map[k] ??= v`), type aliases (generic too),
   ranges as values (`Range<T>`, `step`, `for c in 'a'..'e'`), and annotations
   with names of their own (kept as `@Name` in the package tables, so `@Range`
   and `Range` coexist).
   Setters, field guards and `lazy let` fields of classes (4.1, 4.4) landed
   too (`run/setters_lazy_fields`), then static functions in traits (5.2,
   `run/trait_static_functions`) and delegation with `by` (5.5,
   `run/delegation`).
   Working branch: `claude/type-checking`. How gaps were found: compile
   each `kotlin dovy` block of `spec/02`-`11` with `dovy check` and look for
   "not compiled yet". Done from the cloud thread "Port function-body type
   checking" on 2026-12-15: `x.p ??= v` through a setter, and nested types
   (4.6, `run/nested_types`: `Outer.Inner`, short names inside, private
   unless `pub`; traits nested in a type are not compiled yet), `[]`/`[:]`
   in one branch of an `if` typed from the other, and static members (4.5,
   `run/static_members`: `static const`, `static lazy let`; no `static var`).
   Then conditional compilation `@When` (12.7, `run/conditional_compilation`;
   `crates/dovy_hir/src/when.rs`, `compiler/src/hir/when.dovy`: excluded
   declarations are blanked before the first pass).
   Then any trait implemented for a built-in type (`extend Int : Describe`,
   4.7, `run/builtin_traits`: `Hir::builtin_impls`, resolved in MIR
   `resolve`; Dovy `Program.builtinImpls`, `lower/program.dovy resolve`).
   Then `show()` naming the instance's class (5.6, `run/dynamic_show`:
   `inherit::open_shows` after `derive::shows`, Dovy `openShows`).
   Then wrapping `mut fun`s of values (13.6, `run/wrapping_methods`: the
   wrapper copies `self`, the lambda calls the body on the copy, written
   back after the wrap).
   Then `static const` and `static lazy let` in a trait (5.2,
   `run/trait_constants`: `Cx::trait_statics`, Dovy `traitStatics`).
   Then static properties in a trait (5.2, `run/trait_static_properties`:
   `static get`; `T.x` is not a reflection when `x` names some trait's
   static property; `reflect::META_PROPS` names what it cannot be called).
   Then types nested in a trait (5.2, `run/trait_nested_types`:
   `Cx::trait_nested`, `in_trait` set while a trait's members are read and
   checked; Dovy `traitNested`, `inTrait`). The branch `claude/type-checking`
   is merged into main and kept.
   Then traits declared inside a type (4.6, `run/nested_traits`:
   `Cx::nested_traits`/`trait_outer`, scopes walked as `Item`s by
   `nested_item_here`; Dovy `nestedTraits`, `nestedItemHere`), and paths of
   any depth in patterns (`Outer.Middle.Level.Low`, which failed before).
   Then traits with fields (5.3, `run/trait_fields`, `errors/trait_fields`):
   `TraitDef.fields`; each trait's hidden `Name.parts` value and its
   function computing them (`hir.trait_inits`, `Source::TraitInit`, Dovy
   `traitInits`/`SOURCE_TRAIT_INIT`); the implementing type records the
   entry (`Cx::trait_states`, Dovy `traitStates`), takes the fields first
   (`inherited` counts them, `parent` stays empty) and its constructor
   calls the trait's function (`trait_part`, Dovy `traitPart`). Trait
   members read a field through a required getter and write a `var` field
   through a hidden required `name$set` (`Source::TraitField`,
   `Source::FieldSetter`, Dovy `SOURCE_FIELD_SETTER`).
   Each addition: both checkers (Rust `crates/dovy_hir/src/check.rs`, Dovy
   `compiler/src/check/`), `dovy bodies|evaluated F` equal to `dovyc bodies|evaluated
   crates/dovy_hir/src F`, a `tests/conformance/run/` program agreeing in `run`,
   `run --release` and `interpret`, an `errors/` program, the spec status, the
   guide and `docs/ai/dovy-essentials.md`. When the Rust MIR lowering changes, mirror it in
   `compiler/src/lower` and check with `compiler/tools/lower_compare.py`.
3. **MIR, then driver and tools** (`compiler/src/mir`, `compiler/src/lower`,
   `compiler/src/driver`, `compiler/src/query`). MIR is complete: lowering is
   identical across the whole repository. `dovyc fmt` is done (test
   `selfhost_fmt`). `dovyc lsp` is done (`compiler/src/lsp*.dovy`, test
   `selfhost_lsp`: both servers over the sessions of `tests/lsp.rs`, same
   answers; known differences are listed in the test with their reason).
   It reads its input through `fs.stdin()`. `dovyc test` is done (`compiler/src/test.dovy`, test
   `selfhost_test`): the generated runner, filters, tags, `--fail-fast`,
   `--jobs`, `--race`, `--schedule`, `--coverage`, JUnit and TeamCity
   reports, the same as `dovy test` on a project made for it and on
   Dovy-DB's projects. It runs as `dovyc test` in a project with
   `DOVY_STD`, `DOVY_PRELUDE` and `DOVY_RUNTIME_DIR` set (or `--std`,
   `--prelude`, `--runtime`). Workspaces too (`--group`, `-p`, a virtual
   root testing its members; `check` over the members as well; `build` and `check` run the members in parallel as children named with the hidden `--member`, `test` too, with the members' test runs in turn (`give_turns`/`await_turn` = `giveTurns`/`awaitTurn`: a directory of markers named by `DOVY_MEMBER_TURNS`), `compiler/src/members.dovy` = `members.rs`; the shared `~/.dovy` is locked by `driver/cachelock.dovy` = `cachelock.rs`; (a `dovy` built before 12-16 evening still writes `dovy.lock` beside a member: rebuild `dovy` and do not commit those files, the test `committed_lock_files_name_local_packages_by_relative_paths` refuses them) members keep one build cache at the workspace root (`cache_dir` in main.rs, `cacheDir` in build.dovy) and one `dovy.lock` there (`lockfile.rs` + `workspace_graph` in project.rs = `driver/lockfile.dovy` + `workspaceGraph` in resolve.dovy; every reader and writer of a lock file goes through `lockfile::read|write|path`, `readLockOf|writeLockOf|lockPathOf`, which give a member its own view; test `dovyc_keeps_one_lock_file_for_a_workspace_as_dovy_does`); `compiler/src/driver/workspace.dovy`, a port
   of `dovy_pkg::workspace`). Members at once stream the member in turn (`os.start` with both pipes). `dovy tree` marks optional dependencies (`(optional)`, `(optional, left out)`; `--json` has `used`) in both, and still shows the graph with a warning when a feature cannot be enabled. Features of dependencies (12.7) are in both: `dovy_pkg::features::of_graph` = `featuresOfGraph` in `driver/features.dovy` gives each package of the graph its features, kept per scope (`ProjectScope.features`, read per file by `facts::feature_in` = `Layout.featuresIn`); `dovyc` takes `--features` and `--no-default-features` before or after any command (`main` in main.dovy; `add` keeps its own); the test `dovyc_gives_dependencies_their_features_as_dovy_does`. Optional dependencies too (`Dep.optional`; `of_graph` gives a `Built` with `used` and `off`, `features::pruned` = `takenGraph` leaves the unused packages out of the unit while C/Python libraries and the lock keep the whole graph; `ProjectScope.off` words the error of an import left out; `dovy add --optional`). Imports left out by `@When` bring nothing in: the textual scans for imports (std packages, `import c|openapi|proto`) read `Unit::scan_text` = `scanText` (driver/project.dovy), which is `when::settled` = `settledText`: the file without what every build for the target and features leaves out (tests or not, either profile). `@When` in dovyc reads the target's system (`layout.targetOs`), not the host's. The C libraries of an optional dependency left out are not built (`left_out` + `c_libraries_locked` in project.rs = `cLibrariesLeftOut` + `cLibrariesLocked(..., leftOut)`: their lock entries are kept; test in selfhost_cbuild). Left in 12.7: its Python packages are still installed.
   Hidden helpers for comparing: `dovy unit
   --build` (a unit without tests and dev-dependencies), `dovy mir-text
   --tests` and `dovyc unit-test-mir-lower` (the test view),
   `dovy mir-text --cover` and `dovyc mir-covered` (line coverage).
   `dovyc build` and `dovyc test` check first and print the compiler's
   warnings and errors as `dovy` does (`compiler/src/driver/diag.dovy`;
   errors carry their end and help: `BodyError(.., end, help)`,
   `Problem(.., help)`); `dovyc test` checks the program without its tests
   first, as `dovy test` does. Test: the last one of `selfhost_test`,
   which compares `dovy build` and `dovyc build` on every program of
   `tests/conformance/errors` and `crates/dovy_cli/tests/warnings` (no known
   difference left). An error
   given only a start is underlined over the outermost syntax node there
   (`spanEnd` in `build.dovy`); pass the end at the error when it differs.
   C dependencies built from source are ported for Git repositories and
   source archives (`compiler/src/driver/cbuild.dovy`: CMake, Meson,
   `configure`, Make, the sandbox, `[[foreign]]` lock entries, the same
   `~/.dovy/cache/c/<hash>` directories as `dovy`, so each compiler reuses
   the other's builds). vcpkg ports and Conan references are installed
   the same way (`vcpkgInstall`, `conanInstall`; same cache keys, lock
   entries and messages). Test: `selfhost_cbuild` (its Conan test needs
   `conan` on PATH, its vcpkg test `VCPKG_ROOT` naming a bootstrapped
   vcpkg; a clone of github.com/microsoft/vcpkg bootstraps in a minute).
   `BUILDER` in
   cbuild.dovy carries the toolchain version: bump it with
   `CARGO_PKG_VERSION`, or the cache keys differ.
   Pip environments and pinned interpreters are done
   (`compiler/src/driver/pyenv.dovy`, test `selfhost_python`: same lock,
   `target/python`, unpacked interpreter, generated `python` package and
   messages as `dovy unit`; `dovyc build` links the interpreter and a
   release ships `lib/python` and `lib/cpython`). Downloads go through
   std's `http.Client` (`download.dovy`: redirects, 4 GiB, reqwest's
   status message; test in `selfhost_cbuild`, skipped offline); archives
   are unpacked by std's `archive` (`std/archive/tar.dovy`, spec 17.13:
   `readTar`, `writeTar`, `unpackTar`, `unpack`; test
   `run/archive_tar.dovy`) over `compress.gunzip` and the links and modes
   `fs` gained (`fs.symlink`, `readLink`, `isLink`, `mode`, `setMode`;
   test `run/fs_links_modes.dovy`): no `tar` program is run any more, in
   `unpackArchive` (pyenv.dovy, with `linksOutside = true` as Rust makes
   links as written) or for `git archive` output (fetch.dovy). Windows
   links are untested outside real Windows (wine stubs them). `dovyc fetch [--target T]... [--offline]` is done
   (`fetchProject` in update.dovy; `selfhost_python`), and `--offline`
   may come before the command as with `dovy`. Untyped `import py "m"` modules are bound as in Rust
   (`python.__module`, or the stub's typed binding).
   Both share one `Foreign` with `parseForeign`/`writeForeign` (lock.dovy)
   and `fetchArchive`/`unpackArchive` (pyenv.dovy); each reads the lock
   file again before writing, so neither drops the other's entries.
   Queries after checking are done (`compiler/src/query/session.dovy`):
   `program` lowers the checked unit, `skeleton` is what every function's
   code reads of the rest, `mir:SYMBOL` and `code:SYMBOL` give one
   function's MIR text and LLVM IR (`Session.loadBuild`, `mir`, `code`,
   `target`); the test is in `query_test.dovy`. `dovyc build` does not go
   through the session yet: it keeps its own cache of parts.
   `--offline` (on `dovyc build`, `test` and `update`) and `dovyc update
   [NAMES]` are done (`driver.Fetching` passed to `loadUnit`,
   `compiler/src/driver/update.dovy`; last test of `selfhost_unit`). That
   test found a bug of both resolvers, fixed: a build that found a branch
   or commit dependency in the cache wrote `commit = ""` into dovy.lock.
   `dovyc build --target NAME` builds for another machine
   (`compiler/src/driver/toolchain.dovy` = toolchain.rs + targets.rs;
   `Fetching.target`, `BuildUnit.target`, `Layout.targetOs/targetArch` for
   `Target.os()`/`Target.arch()`, a `target OS ARCH` line in the layout
   text; output in `target/<name>/dev`; C libraries from source, vcpkg and
   Conan, `import c` and pkg-config through the target's toolchain; the
   Python environment of the target). `--runtime DIR` must hold the
   target's runtime (`dovy build --target` leaves it in
   `.dovy-build/<name>` or `target/<name>/dev`). Test: `selfhost_cross`
   (linux-arm64; it runs only with a `dovy` built with
   `DOVY_RUNTIME_TARGETS=aarch64-unknown-linux-gnu`, clang, lld,
   `gcc-aarch64-linux-gnu`, and runs the programs with `qemu-user-static`).
   `import c` reads `long` with the target's width and passes clang the
   target's flags in both compilers (cimport.dovy `windows`, cimport.rs).
   Known gaps:
   `--target` is on `dovyc build` and `dovyc test`; crypto runtimes
   are the host's only, as in `dovy`.
   `dovyc test` reads the runner's results while the tests run, through
   a pipe from `os.start` (test.dovy; it followed a file written through
   `os.run(out = os.Redirect.File(path))` before, spec 17.12, test
   `run/os_run_redirect.dovy`),
   so `--format teamcity` fills an IDE's tree live and the tests' standard
   error shows at once, as with `dovy test`. Programs that keep running
   are in the standard library too: `os.start` gives a `Process` value
   any fiber may use (`stdin`, `stdout`, `stderr` as pipes, `wait`,
   `waitFor`, `status`, `kill`, `signal`, `close`, `detach`; spec 17.12,
   test `run/os_start.dovy`, run on Windows under Wine). The runtime
   keeps the table of started programs (process.rs `children`, fs
   operations 34 to 39; 40 and up are the network's), one `spawn` serves
   `os.run` and `os.start` on each system, and the interpreter has its
   own table (`child.rs`). Fixed with it: a
   blocking call queued behind one that waits for it never got an I/O
   thread (fiber.rs `offload`, `IO_QUEUED`). `group = true` on
   `os.start` and `os.run` ends a program with the programs it started
   (`POSIX_SPAWN_SETPGROUP` and `kill(-pid)` on Unix, a job object made
   on a suspended process on Windows; second request field is 1 for an
   empty environment plus 2 for a group).
   The standard streams are files in the standard library: `fs.stdin()`,
   `fs.stdout()`, `fs.stderr()` (spec 17.10, test `run/fs_stdin.dovy`;
   `File.read` and `readBytes` now give what `readLine` read ahead first).
   `dovyc lsp` uses it, and `selfhost_lsp` no longer skips Windows: the
   Windows build of the test program passes under wine, but `selfhost_lsp`
   itself has not run on Windows yet, so watch that job on main.
   `dovy test --release`, `--changed` and `--doc` exist in both compilers
   (they were refused by both): `--release` builds the runner with the
   release backend in `target/test/release`; `--changed`
   (`crates/dovy_cli/src/changed.rs`, `compiler/src/driver/changed.dovy`)
   asks Git for the uncommitted changes and keeps the tests whose package
   reaches a changed file through imports; documentation examples
   (` ```dovy ` in `///`, spec 18.6; `docexamples.rs`,
   `driver/docexamples.dovy`) are tests named `doc: NAME`, in a generated
   file with its source's path and lines. `selfhost_test` compares all
   three. Also fixed: release traces named generated files of a project
   as the first file (`dwarf.rs`, `dwarf.dovy`), and `dovyc build
   --release` did not set the release profile for `@When`.
   An import that only a file's examples use is not reported as unused
   by builds and tests (the language servers still report it).
   The checks of imports (12.2) are in `dovyc` (15 Dec; `checkImports`
   of `compiler/src/hir/packages.dovy`, the port of `check_imports`): a
   name its package does not have or keeps to itself, the file's own
   package, a name imported twice or declared too; test code imports
   what its project does not export (`Packages.relaxed`, 19.2). They
   were only "imported but never used" warnings before. Compared in
   `selfhost_test` (projects `imports` and `imported`).
   Declaration and member mistakes `dovy` reported and `dovyc` accepted,
   or answered with "internal compiler error: this was rejected without
   a reason", are reported the same now (15 Dec): `var` fields of a
   value, fields in an enum or a value's body, `mut fun` in a class,
   `override` and modifiers in a trait, `weak` fields, a type parameter
   named as a type, `Self` outside a type, a superclass field passed
   with `var`, a property without a type or a body, integer literals
   past 64 bits, a variant or a static member used on an instance,
   `main` without a result type, a `show` of another signature, a field
   whose type depends on itself, annotations on annotation declarations,
   and the checker's "is not compiled yet" messages (`notYetSaid` in
   `compiler/src/check/checker.dovy`). Programs:
   `tests/conformance/errors/declaration_mistakes`, `member_mistakes`,
   `integer_literals_too_large`, `main_result_unwritten`. How they were
   found: `compiler/tools/missing_diagnostics.py` lists the messages of
   `crates/dovy_hir` whose words are not in `compiler/src`; each
   candidate is then a small program both compilers build. A third
   round of 50 programs (15 Dec) found six more, now the same: type
   arguments on a trait's method (`m.go<Int>(1)`, refused by `dovyc`),
   a tuple's element called in place (`t.0(x)`; `dovy` accepted an
   element that is not a function without a word), a modifier a method
   does not take, the range of an unmet bound, a type that takes no
   type arguments, a field read on the type. Programs:
   `run/method_type_arguments`, `errors/call_mistakes`. Still
   `notPorted` (no message of its own) in the Dovy checker: the
   reflection forms listed by `grep notPorted compiler/src/check`.
   A fourth round (warnings, concurrency, annotations, compile-time
   code, a project with packages and tests) found only ranges: an
   `error(start, message)` of the Dovy checker without an end takes the
   widest node that starts there, so a message about the first part of
   a statement underlined all of it; the ten sites found pass the end
   now (`notYetSaid`, `indexCall`, `itemHere`). Two tests of one file
   with the same name are an error in both compilers (spec 19.1).
   A single file's `.dovy-build` is beside its executable in both
   compilers now (`Fetching.singleOut`; `dovyc` used one in the
   temporary directory for every single file).
   A generic function called with types that grow without end
   (`fun grow<T>(x: T, n: Int) = ... grow(Wrap(x), n - 1)`) made both
   compilers run without end; it is an error now (spec 2.13): lowering
   stops at type arguments nested 64 deep (`MAX_TYPE_DEPTH`, `func_id`
   of `crates/dovy_mir/src/lower.rs`, `Program.endless`, reported in
   `check_and_lower`; `funcId` and `Lower.endless` in
   `compiler/src/lower`). Program
   `tests/conformance/errors/generic_grows_without_end`. `shareable` of
   `compiler/src/lower/lists.dovy` took exponential time on deep types:
   it is a search with one `seen` list now.
   Phase 4 step 5 is at 100%. `dovy test --target NAME` and `--no-run`
   are in both compilers (15 Dec, spec 19.12): the tests are built for
   the target into `target/test/NAME` and run through a runner program,
   which is `DOVY_TEST_RUNNER`, then `[target.NAME] runner` of dovy.toml
   (`Manifest.runners` in `crates/dovy_pkg` and
   `compiler/src/driver/manifest.dovy`), then qemu or wine found on the
   `PATH` (`known_runners` in `crates/dovy_cli/src/test.rs`,
   `knownRunners` in `compiler/src/test.dovy`). A run whose runner ends
   without running every test fails. Test: the third of
   `selfhost_cross` (needs a `dovy` built with
   `DOVY_RUNTIME_TARGETS=aarch64-unknown-linux-gnu`, and qemu-aarch64
   for the part that runs). Windows tests were run by hand under wine
   in a container, through a runner script. `dovyc run [PATH] [-- ARGS]`,
   `new NAME`, `tree [--json]`, `why NAME` and `targets` are done
   (15 Dec; `compiler/src/run.dovy`, `driver/deps.dovy`): same output,
   files and exit status as `dovy`, compared by the last test of
   `selfhost_unit`. `dovyc targets` says what each target's toolchain
   needs and nothing about carried runtimes (it is given the runtime's
   directory). `dovyc add`, `remove`, `outdated`, `vendor` and `cache
   clean` are done too (15 Dec; `compiler/src/depscmd.dovy`,
   `driver/deps.dovy`, and `driver/manifestedit.dovy`, which edits
   `dovy.toml` by lines and keeps comments and blank lines where
   `toml_edit` keeps them): same manifest, lock file, `vendor/` and
   words as `dovy`, compared by `dovyc_edits_the_dependencies_as_dovy_does`
   in `selfhost_unit`. Known difference: a key that is not a bare TOML
   key (`--name "a b"`) gets the manifest's message, not the TOML
   parser's. `dovyc search` (`Index.packages` in
   `driver/registry.dovy`) and `dovyc doc --openapi|--graphql`
   (`compiler/src/doc.dovy`, built like a test runner) are done as
   well, compared by the same test and by
   `dovyc_writes_api_documents_as_dovy_does`. `dovyc release` and
   `dovyc publish` are done (15 Dec; `driver/publish.dovy`, and
   `driver/api.dovy`, the public surface a release may not break): same
   commits, tags, manifest, registry entry and words as `dovy`, compared
   by `dovyc_releases_and_publishes_as_dovy_does`. `dovyc sign` and
   `dovyc verify` are done (15 Dec; `compiler/src/sign.dovy`): the same
   key files, `.sig` documents and words as `dovy`, each side verifying
   the other's, compared by `dovyc_signs_and_verifies_as_dovy_does`.
   For them std `crypto` gained ML-DSA-65 (`SigningKey.generateMlDsa65`,
   `toDer`; a key of another algorithm is refused) and `Bytes` gained
   `base64` and `fromBase64` in the prelude (six std packages still
   carry a private copy to replace). The bill of materials is
   done too (15 Dec): `dovyc build --sbom [cyclonedx|spdx|none]` (release
   builds write CycloneDX unasked), `--provenance`, `[build] embed-sbom`
   and `dovyc sbom BINARY` write the documents `dovy` writes, but for the
   hash of each compiler's own program, compared by
   `dovyc_writes_the_bill_of_materials_as_dovy_does`.
   `driver/bill.dovy` is sbom.rs, `compiler/src/sbom.dovy` holds what
   needs the MIR (reached packages, cbom.rs's cryptography: a new
   algorithm of `crypto` goes into both tables), `driver/objfile.dovy`
   reads the symbols and sections of ELF, Mach-O and PE programs, and
   `driver/rtparts.dovy` is written by `compiler/tools/components.py`
   from the runtime's sources (a test says when it is out of date).
   Checked by hand only: the bill of a `windows-x64-gnu` build and the
   section of a Mach-O object. Known differences: a program linked by
   MSVC lists the runtime's `core` alone (`dovyc` writes no linker map),
   there is no `dovy:cpu` (`dovyc build` has no `--cpu`), and a wrong
   `--sbom` format is refused before the build. `dovyc build` now takes
   the working directory's project when no path is given and puts a
   project's program in `target/dev` (or `release`) without `-o`, as
   `dovy build`. `dovyc build --size-report`,
   `[profile.release] size-budget` and `--timings` are done (15 Dec;
   `compiler/src/size.dovy` is size.rs over the symbols
   `driver/objfile.dovy` reads, `Timings.report` in build.dovy): the
   same parts, reasons, phases and messages, compared by the same test.
   Checking and lowering are one step in `dovyc`, counted as `check`.
   `dovyc build --cpu NAME` is done (15 Dec): `Layout.vectorBytes`
   gives `Simd<T, auto>` its width (`vectorBytes` in build.dovy holds
   the lists of `vector_bytes` in main.rs: a processor added to one goes
   into the other; `native` asks clang what this machine has), release
   builds and the optimized part of dev builds are compiled for the
   processor, and the bill names it.
   `dovyc build` builds what is not one program as `dovy` does (15 Dec):
   a C library (`compiler/src/clib.dovy`, the port of clib.rs: archive,
   shared library, exports list and header; the MSVC branch is written
   and not run here), a package without `src/main.dovy` (checked,
   `Checked package`), the members of a workspace with `--group` and
   `-p` (`buildSelected` in build.dovy; `dovyc run -p` too), with
   `--cluster-manifest` and the `Built PATH` lines; a single file's
   program goes to the working directory, its release build to
   `release/`. Test:
   `dovyc_builds_libraries_and_members_as_dovy_does` in selfhost_unit
   (it also compares `cluster manifest|check`, which the code
   generation lane ported in `compiler/src/clustercmd.dovy`).
   Fixed in `dovy` on the way: `build --group ... --cluster-manifest`
   gave every member the manifest of the last one built.
   `dovyc db new|migrate|status|queries|diff` is done (15 Dec):
   `compiler/src/dbcmd.dovy` (db.rs), with `schemaTables` in
   hir/schema.dovy and `repositoryQueries` in hir/repos.dovy. On the
   way: `dovyc build`, `test` and `lsp` did not give the checker the
   project's `migrations/` (`savedUnit` in main.dovy now takes their
   texts), so a repository naming a column or a table no migration
   makes was accepted; it is reported as by `dovy` now. Test:
   `dovyc_manages_migrations_as_dovy_does` in selfhost_unit.
   `dovyc jupyter install|cell|script` is done (15 Dec; `host` and
   `build`, the live session, 23 Dec):
   `compiler/src/jupytercmd.dovy` (jupyter.rs). The kernel is
   `compiler/src/jupyter_kernel.py`, a copy of the one in
   crates/dovy_cli/src that `embed` reads: change both together (the
   test `dovyc_runs_notebook_cells_as_dovy_does` of selfhost_unit
   compares what the two install). One difference, wanted: the
   `kernel.json` of `dovyc` also carries `DOVY_STD`, `DOVY_PRELUDE` and
   `DOVY_RUNTIME_DIR` when they are set at the install, since `dovyc`
   finds its library through them.
   `dovyc dap` is done (16 Dec): `compiler/src/dapcmd.dovy` (dap.rs),
   two fibers and two `shared class` outputs; the fibers plugin is
   `compiler/src/dap_fibers.py`, a copy of the one in crates/dovy_cli/src
   (change both together). Test:
   `dovyc_serves_a_debug_session_as_dovy_does` in selfhost_unit, which
   needs `lldb-dap` and skips without it. Both adapters now end an
   lldb-dap that does not leave within 5 s of its input closing
   (LLVM 18 hangs there now and then, which left debuggers behind).
   `dovyc migrate` is done (16 Dec): `compiler/src/migratecmd.dovy`
   (migrate.rs): `kit`, `profile` and `--from python FILES`. `dovy`
   carries the kit's files; `dovyc` reads them beside its standard
   library (`spec`, `docs`, `tests/porting` next to `std`), and says so
   when they are not there. `py_profile.py` and `py_units.py` are copies
   in compiler/src, like the kernel and the fibers plugin (test
   `the_scripts_dovyc_carries_are_those_of_dovy`). The pipeline needed
   `dovyc check [PATH]` (load, check, lower, print, build nothing),
   which was missing and is in build.dovy now. Tests:
   `dovyc_migrates_python_as_dovy_does` (selfhost_unit, with
   tests/porting/migrate/fake_model.py as the model) and
   compiler/src/migrate_test.dovy.
   Fixed on the way in hir/packages.dovy (`item`): a function of a
   test file that named a private type of its project in its signature
   was refused by `dovyc` alone (19.2).
   `dovyc check --effects NAME` and `dovyc check --watch` are done
   (16 Dec): `effectsReport` in compiler/src/check/effects.dovy
   (`report` of effects.rs; asked through `Layout.effectsOf`) and
   `watched` in compiler/src/build.dovy over the incremental `Session`,
   which now keeps the errors of its last check (`Session.errors`).
   Test `dovyc_explains_effects_and_watches_as_dovy_does`
   (selfhost_unit). Every command and option of `dovy` is now in
   `dovyc`. The Dovy session reuses the bodies the Rust one reuses
   (16 Dec): `bodyKey` of compiler/src/check/incremental.dovy also
   keys the code written for a type (with where the type is, as `key`
   of incremental.rs), `lazy let`s, setters, lazy fields and the
   function a subclass runs for its parent; before, about 130 small
   bodies of the prelude were checked again after every edit. Not
   keyed yet: a property that reads a field for a trait, and the
   `main` of a script. tests/incremental has `classes_*` versions.
   Done 16 Dec, in both compilers (they were specified and in neither):
   `dovy run --watch` (crates/dovy_cli/src/watchrun.rs;
   `watchedRun` in compiler/src/run.dovy: the change is built first,
   a build that fails leaves the last one running, the old program
   gets `SIGTERM` and five seconds, the program runs from a renamed
   copy `NAME.runN` so no build writes a running file) and `dovy task
   [NAME] [-- WORDS]` (task.rs, `manifest::tasks` of dovy_pkg;
   compiler/src/taskcmd.dovy, driver/tasks.dovy: `[tasks]` of every
   dovy.toml from the working directory up, run in the declaring
   manifest's directory, `DOVY_TASK_CHAIN` refuses a task that runs
   itself). Test `dovyc_runs_tasks_and_watches_runs_as_dovy_does`.
   With them the standard library hears the request to end (17.12,
   "Ending in order"): `os.awaitShutdown()`, `os.shutdownAsked()`,
   `http.Server.serveUntilShutdown(app)` (std/os/shutdown.dovy; the
   runtime's operation 54, answered before the network's numbers;
   `shutdown_asked` of sys.rs for Unix and Windows; a second request
   ends the program at once). Test `programs_end_in_order_when_asked`.
   Left there: the Windows side is compiled and not run (Wine has no
   console to close), a Windows service's stop is not an event yet,
   and replacing functions in the running program (18.7).
   `SIGHUP`, `SIGUSR1` and `SIGUSR2` are events since 16 Dec
   (`os.signals(Signal.Hangup).next()`, std/os/signals.dovy;
   `signal_count` of sys.rs, operation 54 with `signal KIND [SEEN]`;
   the count a `SignalEvents` told of is in a small shared class so
   that no fiber waits with a lock held).
   A fiber in `awaitShutdown` is woken by the request since 16 Dec
   (`sleep_until_asked` and `wake_asked` of fiber.rs: a sleep the
   request ends early; `ask_watcher` of sys.rs reads the pipe the
   handler writes to).
   `dovy test --watch` (19.12) is in both since 16 Dec (`watched` of
   test.rs, `watchedTests` of compiler/src/test.dovy, over what
   `run --watch` reads, with the test code; same test).
   Scripts (18.7) are whole in both since 16 Dec: `//! dep:` lines
   (`script_dependencies` and `script_manifest` of dovy_pkg,
   `add_script_dependencies` and `graph_of` of project.rs;
   `scriptDependencies`, `scriptManifest`, `addScriptDependencies`,
   `graphOf` in compiler/src/driver), the build `dovy run FILE` keeps
   in `~/.dovy/cache/scripts` (scripts.rs; `KeptScript` in
   compiler/src/run.dovy, with its own key), and `fmt` on a script.
   Test `dovyc_runs_scripts_with_dependencies_as_dovy_does`.
   Idea beyond them: `dovyc build` through the query session.
   Configuration files (24.3) are in `dovyc` (15 Dec): `dovyc build` and
   `dovyc test` check `config/*.toml|yaml|yml|json|properties` against
   the program's `@Derive(Config)` types and `dovyc lsp` publishes their
   problems and answers completion, hover and go to definition in them.
   `compiler/src/configfiles` is the port of `crates/dovy_cli/src/config`
   (`files.dovy` the readers, `meta.dovy` the settings, `check.dovy` the
   problems, `editor.dovy` completion and hover) and
   `compiler/src/hir/configmeta.dovy` reads the settings from the first
   pass (`Collected.configMeta()`). Fixtures in
   `crates/dovy_cli/tests/settings`; the last test of `selfhost_test` and
   `configuration_files_are_checked_and_completed` of `selfhost_lsp`
   compare with `dovy`; they also cover, since 15 Dec, find references
   and rename between fields and keys, quick fixes (`Problem.fix`), hover
   with the value per profile and required settings per profile
   (`projectProblems`, files in `readOrder`). The build cache's key holds the files' texts, and
   their warnings are shown again with a cached build. Known difference:
   a TOML or JSON file that does not parse is reported in the words of
   the standard library's parser, not the Rust crates' (`toml`,
   `serde_json`). `dovyc config metadata` and `dovyc config schema`
   (`compiler/src/configcmd.dovy`, `configfiles/describe.dovy`) write
   the same JSON, compared at the end of the same `selfhost_test`. Fixed in `dovy` with it: the place of a problem on a line
   longer than 160 characters named the column in the shortened line.
4. **CI and Windows** (this file's author). Done: CI is split. Pushes to lane
   branches run only linux-x64; main and manual runs run all 12 jobs. A manual run
   can take a `probe` input that runs one command on one runner (see
   `.github/workflows/ci.yml`). `DOVY_RUNTIME_STATS=1` prints scheduler counters
   when a program ends, including the places that take the scheduler's lock most.
   Fixed with those counters: Windows Dovy-DB cluster tests went from 1,900 s to
   about 155 s, because threads are now woken after the scheduler's lock is let
   go and preemption polls no longer take the lock. Refused loopback connections
   no longer take 2 s on Windows (`SIO_TCP_INITIAL_RTO`).
   Fixed on 14 Dec (second account):
   - The 2 Dovy-DB tests that timed out on windows-x64 (membership, "a
     cluster grows from 3 nodes to 6"). A probe showed node 1's Raft service
     stopping when a range came back to it: the dropped group's `FileLog`
     still held its file open, and Windows refuses to rename over an open
     file, so reopening the log failed. Raft logs are now closed when their
     group leaves a node or the service stops (`LogStore.close`). Verified
     on the runner: the whole db/cluster suite passes on windows-x64.
   - `cancelled()` takes no lock while nothing is due: each worker keeps
     when its first sleeper or timer is due (`Worker.due`). Measured with
     `DOVY_RUNTIME_STATS=1` on bench/general/channels: lock holds went from
     1,125,155 to 750,162.
   - The leak in `cluster_shard_moves` (about 1 run in 2,500 with
     `DOVY_THREADS=2`: a whole simulated node, about 560 blocks, left
     allocated). The root was a `Task` with a count of 1 that nothing held:
     task blocks were counted as plain words, yet a scope keeps its tasks in
     a shared object, and the spawner and another carrier let go of one at
     once, losing a release. Task blocks are now counted atomically. Also
     fixed on the way: a task spawned while its `TaskScope` closed was added
     after `close` had taken the list, and nothing cancelled or waited for
     it; `spawn` now cancels it, waits, and fails as a closed scope does.
     After the fix, 6,500 stress runs gave no node leak.
     `DOVY_CHECK_LEAKS=list` lists the blocks a leak report counts, with
     their drop functions (symbolize with `nm` and `atos`) and contents.
   - Dev builds of programs were 90% Cranelift time, unoptimized: Cranelift
     and `dovy_codegen_cranelift` now build at opt-level 3 in dev. A dev
     build of `cluster_simulation` went from 38.9 s to 8.9 s on windows-x64;
     cargo's own build time there did not change (2m16s).
     This is most of the macos-x64 time too (conformance dev/mixed shards).
   - 15 Dec: CI runs on main are no longer cancelled by newer pushes
     (`cancel-in-progress` only off main). Lanes pushed to main every few
     minutes, so every full run was cancelled and main had no finished run
     after 01:26Z on 15 Dec. GitHub keeps the newest waiting push per
     group, so main now gets a full result about every hour. The failures
     of that last finished run (`cargo fmt` in selfhost_test.rs,
     `errors/reflection_construct.err`) were already fixed on main.
     The first uncancelled run (a5a06db) had all 6 conformance shards
     green; every platform job stopped at Lint: CI uses the newest stable
     Rust (1.100), whose clippy flags more than the container's 1.97. Lint
     before pushing with `rustup toolchain install 1.100.0 --profile
     minimal -c clippy` and `RUSTFLAGS="-D warnings" cargo +1.100.0 clippy
     --workspace --all-targets` (fixed on main 68d5312).
     The next run (2156399) passed Lint; linux-x64, linux-arm64 and
     macos-arm64 then hit their 3 h limit in db/s3's test: closing an HTTP
     server waited for idle kept-alive connections, which the S3 client
     keeps. `Listening.close()` now closes idle connections and `serve`
     returns Ok (main 659047f, `run/server_close_idle.dovy`).
   27 Dec, paused by the owner at 10:20, nothing left unpushed. Main's full
   run 52077150087 (722505c3, the first with all of these fixes) was still
   going; what to read in it:
   - windows-x64 had been stopped at its 350 minutes. On a runner (`CI`
     set) the interpreter's suite now runs three programs at once and the
     incremental check one per processor. Whether windows-x64 now fits is
     not confirmed.
   - macos-arm64 was cancelled there after 15 minutes without a runner:
     run that job again alone once the run has ended.
   - `rust-cache` in ci.yml is shared between Ubuntu versions: a probe on
     ubuntu-22.04 must go without it, or aws-lc does not link.
   - Rehearse release.yml's Linux steps on ubuntu-22.04, which it uses,
     not on ubuntu-latest: its clang is 14, and `dovy-monitor` needs 15
     (installed since 05842093).
   Fixed on 15 Dec:
   - `os.run` no longer ends the program with SIGPIPE on macOS when the
     child stops reading its input (`F_SETNOSIGPIPE` on the pipe). EPIPE
     still just ends the input: the child chose not to read it, and
     `os_run` expects such a run to succeed, so it is not reported.
   - A cancellation (scope closing, failed task, outer timeout) that came
     while a timeout's reason was set, or while a `close()` held one back,
     was dropped; the timeout took the failure as its own and the task
     never ended, so `TaskScope.close()` hung. It now waits beside the
     timeout's and follows when that timeout ends (runtime and
     interpreter). Conformance `run/timeout_cancelled_from_outside`.
   - The second `cluster_shard_moves` leak (3 blocks, `ContextValues<
     Deadline>`): at exit the `lazy let`s were released before the garbage
     cycles were collected, and a `Replicated` in a cycle ran its `close()`
     then, reading the freed `__deadline` key. Exit now collects cycles
     first, resets each `lazy let` before releasing it (a read computes it
     afresh) and repeats until a round releases nothing. Conformance
     `run/lazy_let_released_in_order`. Found with `DOVY_CHECK_LEAKS=list`,
     which now prints where each block was made and last retained (return
     addresses; slide them by the `dovy_rt_alloc is at` line, then `atos`).
   - `fs.rename` replaces an open file on Windows too (FileRenameInfoEx with
     POSIX semantics, falling back to MoveFileExW). Conformance
     `run/fs_rename_open`.
   - The first full main run after the Cranelift change (49504325531,
     2156399) never finished: every platform job hung in `Test`, in
     `the_database_packages_pass_their_tests`, on `dovydb_s3_test`. The
     test ended, then waited for its HTTP server task; the server waited
     for its workers, each parked on a kept-alive connection of an S3
     client that the test would release only after that wait.
     Fixed on main by 54714ea (`Listening.close()` closes the idle
     kept-alive connections; busy ones end after their answer), which
     landed beside this lane's own fix of the same hang. Checked in the
     cloud: the S3 test takes 0.02 s, and the whole `dovy test --group db`
     and the HTTP conformance programs pass.
   - Full run by hand on 36cf7f0 (49547168598), the first whose platform
     jobs got through `Test`; fixed from its failures (15 Dec):
     the interpreter kept a task's failure that its owner held past the
     end (`catch_failure` leak; `drop_task_failure` as in the runtime);
     the interpreter removed a link to a directory as a directory on
     Windows (`fs_links_modes`); the Windows runtime refused paths past
     260 characters (`archive_tar`; `Wide` now makes such a path whole
     and absolute behind `\\?\`, but a link's target stays as written);
     `bytes` and `fs_open_files` wrote to `/tmp`; `os_run_redirect` used
     one directory for the builds the suite runs at once; the busy loop
     of `cluster_clock_drift` stayed under Windows' 16 ms processor
     clock in release; `structured_concurrency` (outer task 40 ms against
     a 50 ms region) and the timers example of docs/09 were too tight
     for a loaded macOS runner; the IntelliJ grammar table was stale.
     `run/fs_rename_open` passes on windows-x64 (probe 49547228251).
   Left:
   - Main run 49607278055 (2ba5acb) confirmed the fixes above on every
     platform but one: the interpreter still failed `fs_links_modes` on
     Windows; fixed since (a link to a directory goes through
     `RemoveDirectoryW`; passed in windows-x64 probe). Also fixed since:
     `dovyc lsp` read `file:///C:/...` as `/C:/...` (every selfhost_lsp
     test failed on Windows), and `dovyc fmt --check` printed `/` where
     `dovy fmt` prints `\` (selfhost_fmt). Still failing there, not this
     lane's yet: `verify::tests::every_conformance_program_is_proven`
     (linux), `site/llms-full.txt` out of date, `selfhost_llvm`
     (linux-x64), "a cluster grows from 3 nodes to 6" on windows-x64
     (serialization failures under load), and selfhost_test on
     windows-arm64 (`annotations.dovy`, `code.dovy`: dovyc exits 1).
   - macos-arm64, release builds: `dev_and_release_builds_agree` seed 11
     fails because the trace of a list index out of range shows only
     `at List.get<Int> <prelude>:133` (dev and Linux show `at main`): the
     stack walk does not reach `main` from an inlined prelude frame there.
   - macos-x64 after the Cranelift change (main run 49607278055): `Test`
     took 4 h 19 min, within the job's 5 h. `selfhost_lower` went from
     over 34 min to 4 min; the longest binaries now are conformance
     (69 min, dev, release and mixed at once), interp (46), incremental
     (43) and selfhost (30). If it nears 5 h again, skip `mixed` there.
     Its failures in that run: `seq_time` and `cluster_simulation` on one
     carrier (timing on a slow runner, not yet looked at), the Dovy-DB
     tests, `string_search` unproven by the MIR verifier, llms-full.txt. Before
     it, `selfhost_lower` ran over 34 min there (1m46s on macos-arm64), and
     conformance shard 0/6 took 39 min dev, 56 min release, 99 min mixed.
     If still slow, give macos-x64 its own conformance job or skip `mixed`.
   - "transfers under repeated partitions" failed once on windows-x64 (run
     49381345614), then passed 6 times in a row on the runner: a flake.
5. **Packaging and releases**: see "Releases and packages". v0.2.0 is
   being published (16 Dec). Left: submit winget (owner's account), the
   optional `PACKAGES_TOKEN` secret, and the Marketplace tokens. VS Code
   Marketplace: publisher `nmoualek` (extension id `nmoualek.dovy`), trusted
   publishing from release.yml (OIDC, no secret). Open VSX: secret `OVSX_PAT`
   (namespace `nmoualek`). JetBrains: `PUBLISH_TOKEN`, or Keychain item `dovy-jetbrains` on the Mac, for
   `editors/release-intellij.sh`.
6. **Language survey** (branch `claude/language-survey`; the older
   `claude/project-thread-8lc4ay` is fully merged). The report is
   [docs/research/language-survey.md](docs/research/language-survey.md): Mk,
   Blood, Zig, Mojo, Odin, Jai, Vale, Roc, Koka, Austral, Hylo, Pony, Nim and
   others, and 15 ranked proposals with gain and cost. The accepted ones are
   rows of `spec/roadmap.md`, section "Ideas adopted from other languages".
   Done and merged: `min`/`max`/`clamp`, `String.byteAt`,
   `String.editDistance`; `bench/general/levenshtein` in every language;
   Zig programs for every benchmark but `regex`; `wrappingAdd`/`checkedAdd`/
   `saturatingAdd` (and `Sub`, `Mul`) on every integer type in both
   compilers (`run/explicit_overflow`); inclusive-range loops proven in range
   and elements carried between loop turns (`run/carried_elements`;
   Levenshtein 1.75 G cycles to 1.38 G on the Mac, C 0.99 G);
   `collections.Pool` with generational `Handle` (`run/collections_pool`);
   `@NoSuspend` in both checkers and `dovy check --effects NAME`
   (`errors/no_suspend`); `@MustConsume`/`@Consumes` in both checkers
   (10.14, `errors/must_consume`); error return traces (9.4, both compilers,
   runtime `dovy_rt_err_start`/`_pass`/`_trace`, interpreter,
   `run/error_traces`, `main_args.stderr` and `script.stderr` now show them;
   `dovy test` prints them under a failing test's error);
   `errors/reflection_construct` fixed (de721e9d left `construct` out of
   the reflection calls); `@Soa` value types in both compilers (4.8,
   `PSoa` companion, `run/soa`, `errors/soa`); the whole-build fingerprint
   (21.3, `crates/dovy_cli/src/fingerprint.rs`: an unchanged `dovy build`
   or `dovy run` is skipped; `DOVY_FINGERPRINT=0` turns it off, as
   `tests/cache.rs` does for the object-cache test); a SwissTable index
   for `Map` tried and set aside (slower on `hashmap`, numbers in the
   roadmap row); `editDistance` of ASCII strings above 64 bytes
   bit-parallel a word per 64 bytes (`run/edit_distance_blocks`, 23x fewer
   cycles at 1000 bytes). A Mk column in `compare.py` with `main.mk` for
   Levenshtein, n-body and spectral norm (outputs checked, not timed);
   `chart.py` and the site have Zig and Mk colours, and the site can switch
   between machines (`deploy.sh` writes `data/machines.json` from the
   newest `*-languages-<machine>.json` of each machine; Linux stays first).
   **Full `compare.py` runs moved to the cloud** (owner, 14 Dec): never run
   the whole comparison or any long benchmark on the Mac, it slows the
   other lanes; a cloud thread does the full multi-language run and the
   README, site and HISTORY figures. A quick single-program timing to check
   a compiler fix is fine.
   Toolchains on the owner's Mac (M5 Pro): `source ~/.dovy-bench/env.sh`
   sets every `BENCH_*` variable (Homebrew clang, rustup rustc, Go, Zig,
   OpenJDK, Node, PHP, Python 3.15, .NET 11 in `~/.dovy-bench/dotnet`, Mk
   0.13.0 built from source in `~/.dovy-bench/mk-src` on brew `llvm@21` and
   `lld@21`). Blood is skipped: its bootstrap compiler is an x86-64 Linux
   binary, it needs LLVM 18 and has no release tag. On macOS `run/os_run`
   fails before and after this lane's changes (SIGPIPE writing to a child
   that does not read its input): a runtime bug for the platform lane.
   Cloud run of 14 Dec done (`bench/results/2026-12-14-languages-linux-x64.*`,
   56 minutes, latest toolchains, 11 languages): Mk programs now exist for
   every cross-language benchmark, and five whole programs were added in all
   11 languages (`apps/json`, `graph`, `tasks`, `mapreduce`, `inventory`).
   Dovy leads the kernels but trails C, Zig, Mk, Rust and Go on the whole
   programs: `tasks` takes 20.7 s (about 40 us per `async` task, growing
   with the task count; Go 0.37 s) and `graph`/`inventory` take about 2x C
   (string-keyed maps, priority queue of values, lists inside maps). These
   are the next performance targets.
   Worked on 15 Dec (see `bench/results/HISTORY.md`, sections of that day,
   and `bench/results/2026-12-15-pm-gate-linux-x64.md`): `tasks` went from
   about 65 times C to 2.7 times (1.2 to 2 s for a million tasks, every
   run; Go 0.9 to 1.3 s on the same machine; the C reference starts no
   task), `graph` meets its gate when C's time does not move (1.3 to 1.6x),
   `levenshtein` meets it (1.47x), `inventory` is at 1.68x (what is left
   is memory reads per lookup, not instructions). The scheduler
   (`crates/dovy_runtime/src/fiber.rs`) no longer takes its one lock for
   queues, task start, end or join, and wakes the fibers waiting on one
   condition a few at a time. Left for `tasks`: the cost of each task
   (a record of about 450 bytes, a stack for each parked sender) and the
   receiver's path under contention.
   15 Dec (cloud thread): the lane branch `claude/language-survey-b` was
   merged into main (branch kept). Also done then: `@NoAlloc` and `@NoFail`
   (11.6), proved on the MIR in both compilers (`crates/dovy_mir/src/effects.rs`,
   `compiler/src/mir/effects.dovy`; loop counters stepped after their test
   are proven not to overflow; `errors/no_alloc_fail`); wavefront kernels
   `text.localAlignmentScore`, `text.globalAlignmentScore`, `math.dtw` and
   lane-wise `Simd.wrappingAdd/Sub/Mul` (`run/wavefront`, 27.5); a build
   that printed a warning records no fingerprint, so warnings print again.
   The two-row Wagner-Fischer function over bytes is recognised in both
   compilers (`lower/idiom.rs`, `compiler/src/lower/idiom.dovy`, shapes as
   text, `DOVY_SHAPES=1` prints them) and runs `__byteEditDistance`;
   `@AsWritten` opts out, and the `levenshtein` benchmark carries it.
   Fix classes: `FixClass` on the editor's quick fixes (lsp/actions.rs),
   `dovy fix [--compiles] [--dry-run]` and `dovy check --json` (fix.rs,
   through `lsp::analyze`), mirrored in `compiler/src/fix.dovy` (dovyc
   has `check --json` only, not plain `check`).
   `Simd` search: crates/dovy_runtime/src/search.rs (SSE2/NEON first+last
   byte filter) behind `__find` and `split`; `Bytes.indexOf/indexOfAny`
   and `String.indexOfAny` in the prelude (`run/string_search`). Build
   speed: mixed dev builds compile the LLVM part on a thread beside
   Cranelift; clang's version is asked once a process.
   Left: in-place patching of dev binaries (roadmap build-speed row). Mk
   benchmark programs exist on main; the cloud thread runs the comparisons.
   Cloud run of 15 Dec afternoon (`bench/results/2026-12-15-languages-linux-x64.*`,
   about 70 minutes; `bench/toolchains/setup.sh /opt` installs every toolchain
   in about 10 minutes and writes `/opt/bench-env.sh`): Dovy is ahead of Zig
   (1.04x), C (1.09x) and Rust (1.15x) and level with Mk (1.00x). Losses left,
   largest first against Mk: `json` 0.56x, `graph` 0.58x, `format` 0.67x,
   `words` 0.70x; against C on the whole programs `tasks` 0.31x and
   `inventory` 0.57x.
   Evening run (same files, replaced): Dovy ahead of all ten (Mk 1.01x,
   Zig 1.06x, C 1.07x, Rust 1.17x) after inline short strings. A full run
   with `--json` now times the builds after the timed runs (about 25
   minutes more); `--no-builds` skips them, `--builds JSON` redoes them.

7. **Phase 3, services** (cloud thread, 14 Dec). Done: Kafka admin checked
   against a real broker (Apache Kafka 4.4 in KRaft mode with librdkafka 2.3
   installed in the cloud container; `packages/kafka` tests run against it
   when `KAFKA_BOOTSTRAP` is set); streamed HTTP/2 bodies (`Router.stream`,
   `Exchange`, `Client.stream`, `ClientStream` in `std/http/streams.dovy`,
   chunked over HTTP/1.1); gRPC streaming calls as `Seq` in both directions
   and server reflection v1/v1alpha (descriptors encoded by both compilers'
   proto generators; checked with `grpcurl`); GraphQL `@Subscription`
   (graphql-transport-ws and server-sent events). A subscription of a
   class with a `var` field counts as `@ParksLocked`, as do the generated
   members that serve it, because the parking proof sees `seq { }` start a
   task. Phase 3 finished on 15 Dec (decision row of that day): GraphQL
   interfaces (`T.implementations`) and typed clients (`@GraphQLClient`),
   the runtime and collections suites, `Seq` chains fused into one loop in
   both compilers. Moved to Phase 7's "Performance in depth" row: the
   suites' misses (JSON 3.5x, `Set` 1.96x, `List` 1.20x, `ConcurrentMap`
   16x, its writes dominated by path copying of `PersistentMap` and reads
   by retain/release per node), `mir(instance)` (lowering now 11 to 23%
   of a dovyc build; a per-function cache needs the lowering state's ids
   replayed or remapped), the gate machines and per-merge runs.

8. **5.3 Dovy-Stream** (cloud thread, 15 Dec; `stream/`). Done: the
   broker (`stream/broker`, package `dovystream`) answers 27 Kafka APIs,
   all in their flexible versions (versions in `codes.dovy` `apis()`),
   Fetch with KIP-227 sessions (`fetch.dovy`), the flexible-only admin
   APIs in `admin.dovy` (DescribeCluster, List/DescribeTransactions,
   DescribeProducers). Every handler reads and writes through codecs
   generated from Kafka 4.4's JSON schemas: `python3
   stream/tools/kafka_messages.py DIR` (DIR = `common/message` extracted
   from kafka-clients-4.4.0.jar) writes `messages.dovy`; add a message to
   its MESSAGES list to get its codec. Not offered yet: topic IDs (all
   zero, so Fetch 13+, Produce 12+), KIP-890 transactions v2
   (InitProducerId 5, EndTxn 4+), KIP-848 ConsumerGroupHeartbeat. Keeps
   each record batch as one Dovy-DB key (`"b" topic 0 partition offset`),
   and runs alone (`StreamServer.start`) or as a cluster
   (`StreamServer.startCluster`, `cluster.dovy`): each partition a Raft
   group on its replicas, the metadata a Raft group on every node, the
   group coordinator on the metadata leader. `stream/server` is the
   `dovy-stream` command (`--node-id`, `--cluster`, `--seeds`, `--nodes`
   for a cluster, `--join` for a node added later, `--reassign-after`).
   Replicas move by themselves: every node watches the members with label
   `dovy-stream` (`streamLabels(id)`), the coordinating one makes a joining
   node a metadata voter and evens replicas out; a node lost past the grace
   has its replicas moved (`MetaCommand.Reassign` plus a voter change via
   `stream.members` on the group's leader; the new replica replays the
   group's whole Raft log, which is never compacted yet). Raft needs a
   majority, so rf=2 partitions stop when one replica is lost. Tests:
   `cd stream/broker && dovy test` (librdkafka; needs `librdkafka-dev`),
   `stream/tests/clients.py` against a running broker (kafka-python,
   confluent-kafka), Kafka 4.4's tools by hand. Transactions (`txn.dovy`):
   the broker is the transaction coordinator, each transactional id's
   state one Dovy-DB key "x"+id changed by `TxnCommand`s (in a cluster,
   `MetaCommand.Txn` entries of the metadata group); `EndTxn` writes the
   markers and completes before answering; partitions track each
   producer's open transaction (`ProducerState.txnFirst`) for the last
   stable offset and keep aborted ranges under "A" keys.
   `stream/tests/transactions.py` checks exactly once with confluent-kafka.
   The `kafka` package's transaction calls are now resumed with a 1 ms
   timeout so they never hold a carrier thread (blocking C calls
   deadlocked tests that run the broker in the same process). Log
   compaction (`compact.dovy`, codecs in `codecs.dovy`: LZ4 frame and
   Snappy decoded locally) cleans each replica's copy on its own.
`stream/tests/sessions.py` checks fetch sessions with raw requests.
   Tiered storage (`tier.dovy`): `StreamOptions.tier` = `TierStore.directory`
   or `TierStore.s3` (`--tier-dir`, `--tier-s3 s3://B/P`); the leader
   uploads closed runs as `TOPIC/PART/BASE-LAST.seg` and proposes
   `PartCommand.Tier`; segments are "R" keys; fetches below the first local
   batch read the segment (cache `SegmentCache`); `tierNow()` for tests.
   Partition Raft logs are compacted with snapshots (`snapshot.dovy`,
   every `snapshotEvery` entries and right after each Tier), installed by
   replicas behind them. Simulated fault runs (`sim_test.dovy`, 16 Dec):
   three brokers on `cluster.simulate` under `deterministic(seed)`, using
   `StreamOptions(listen = false)` and `StreamServer.call(api, version,
   body)` in place of sockets; a run replays across processes only with
   the same `DOVY_HASH_SEED`. To sweep seeds, run the chaos function for one
   seed per process (a test has a 60 s real-time limit). Topics now store
   their replication factor (`Topic.replication`); `watchMembers` runs
   `rebalanceReplicas` (with `trimSurplus`) and `syncVoters` every 5 s.
   Client suites (16 Dec): librdkafka 2.16's `tests/` passes 85 of 85
   against three `dovy-stream` processes (82 with a node killed partway),
   franz-go's `pkg/kgo` passes with `KGO_TEST_RECORDS=50000` (its own
   `TestOptValuesCoversEveryOption` needs its source tree). What they
   drove: consumer groups stored through the metadata (`StoredGroup`, key
   "G"+name, `MetaCommand.StoreGroup`/`DropGroup`; `Groups.reset` on a new
   metadata term), `RaftService.leader`/`term` read a `LeaderBook` instead
   of a round through the service loop, `streamRaft()` uses KRaft timings
   (electionTicks 50, heartbeatTicks 5 at 20 ms ticks) and a new group's
   first voter stands at once (`Raft.hurry`), partition applies are not
   synced (Raft log keeps them; the DB is synced before a snapshot) and run
   in their own lane beside the metadata's, transaction markers carry the
   transaction's serial (`TxnState.ended`, `PartCommand.Marker`,
   `ProducerState.markers`) so a retried proposal cannot abort the next
   transaction, placement and `Metadata` skip nodes missing from the
   members, `__consumer_offsets` is listed (internal). Dovy-DB compaction
   streams (`mergeNewest`, size-tiered `compactTiers`) and large partitions'
   snapshots list their batches for replicas to pull (`stream.batches`).
   franz-go's whole suite then passed at its default 500,000 records per
   chain (12 min) after more fixes: Raft logs within a node-wide budget
   (`StreamOptions.raftLogBudget`, `snapshotBytes`), group logs synced side
   by side each round (`fs.File.dataSync()` -> `DataSync`,
   `LogStore.dataSync`), applier lanes that never block the Raft loop
   (`LANE_CAPACITY`), a leader that serves a partition or coordinates only
   once it applied every command before its term (`RaftService.readyAt`,
   `Replication.serves`), `Groups.reset` keeping groups newer than their
   records, `submit` retrying on a stale leader book. How to run the
   suites: memory note dovy-stream.md. Benchmark against Kafka 4.4.0
   (16 Dec, `bench/stream`: kafka.sh, dovy.sh, run.sh, chart.py; summary in
   `bench/results/2026-12-16-stream-vs-kafka-linux-x64.json`, chart on
   ecosystem.html#stream). First run: producers 5 to 18% of Kafka and
   slowing as the store grew; perf showed Dovy-DB merging tables inside
   the write path (`Db.flush` -> `compactTiers`) and software CRC-32C.
   Fixed: `dovy_rt_crc32c` uses SSE 4.2 / Arm CRC; `dovy-stream` opens its
   DB with `Options(memtableBytes = 64 MiB, maxTables = 10)`; Raft's
   FileLog CRC uses `Bytes.crc32c()` (was a byte loop, a third of a
   leader's CPU). Rerun: one node producers 33 to 79% of Kafka; three
   nodes 23 to 47%; consumers 74% (one node) and 108% (three); the third
   three-node run still slows during big inline merges. Now ~45% of a
   leader's CPU is fiber parking and context switches (runtime). Then (16 Dec afternoon): Dovy-DB
   `Options(backgroundMerges = true)` merges tables in a fiber
   (`Db.startMerge`/`pollMerge`/`finishMerge`, `mergeFiles` reopens tables
   by path; the new table is installed at the next flush or call; writes
   wait only at 3 x maxTables), on in `dovy-stream`. And
   `settleLogs` (snapshot.dovy, every second): past `raftLogBudget`, the
   partitions holding the most Raft log get a `PartCommand.Settle`, so idle
   partitions stop keeping a node over budget (which made every busy
   partition snapshot after each entry: third 3-node run 3x slower).
   Rerun: one node producers 44 to 81%, consumers 80%; three nodes
   producers 20 to 39%, consumers 97%; 3-node runs vary ~25% (merges share
   the 4 cores and disk). Left then (5.3 at 96%; set to 100% on 18 Dec by
   lane 15, the throughput work moved to Phase 7's performance row): fiber
   switch cost in the runtime, the docs. Both done 19 Dec (entry below).
   Findings of 16 Dec evening (acted on 17 and 19 Dec): a 3-node leader uses only
   ~0.6 core during a produce run, so the cluster waits, it is not CPU
   bound; park_locked's self time is idle spinning (`spin`, SPIN_NANOS 50
   us). DOVY_THREADS=2 per node gave ~+10%. Skipping the Raft log's fsync
   (FileLog.sync/dataSync made no-ops, experiment only) took 3 nodes from
   216k to 389k rec/s (100 B) and 25k to 48k (1 KiB) on the first run:
   Kafka never fsyncs with acks=all, so next try an opt-in
   `--no-sync` for clusters (durability by replication, Kafka's model,
   documented as such) and group commit across Raft groups. Also
   RaftService.serve (std/cluster/consensus/service.dovy) walks the whole
   `waiting` list for every committed entry (quadratic under load): key it
   by (group, index). DONE that evening: waiting keyed by (group, index)
   (b1b2106a, 216k -> 277k rec/s 100 B on 3 nodes) and `--no-sync` in a
   cluster = `RaftService.start(syncEntries = false)`: logs synced only on
   a term change (362k rec/s 100 B, 41k 1 KiB; Kafka 495k / 100k). Republished (raw has dovy-3-nosync too): sync 1 node 41-88%, 3 nodes
   24-52%, consume 91% / 137%; nosync 1 node 60-110%, 3 nodes 31-65%. Quick 3-node check script: two runs of p100-all and
   p1k-all on 8-partition RF 3 topics with Kafka's perf tools against
   bench/stream/dovy.sh 3 (DOVY_STREAM picks the binary).
   **17 Dec (thread "Finish Dovy-Stream", new account).** Runtime: a
   carrier spins for work only while fewer than half the running carriers
   spin, for an adaptive 2-50 us (`spin`, `SPINNING`, `Worker.spin_nanos`,
   stat "spins skipped"); park_locked's idle spin had been 15% of a
   leader's CPU. Small buffered writes to regular files (WRITE_FD/WRITE_AT,
   <= 1 MiB, fstat S_ISREG) run on the carrier instead of an I/O thread
   (`fs::write_inline`). 3 nodes: 213k -> ~270k rec/s (100 B), 25k -> 32k
   (1 KiB); 1 node 1 KiB 64k -> 80k. What is left on 3 nodes is OS thread
   wake-ups (futex, ~20%: io threads for fsync, epoll poller, cond
   signals), memmove of Bytes copies (~10%: Db.write/flush, Raft
   FileLog.write, ByteBuffer.addBytes, fs text API copies), and fsync
   waits; next ideas: one shared Raft WAL per node (group commit across
   partitions, as TiKV's raft-engine), fewer copies in the fs API.
   Security: `--tls-cert/--tls-key` (TLS 1.3 on the client port, one
   listener), `--sasl` (sasl.dovy: SaslHandshake 0-1 with v0 bare frames,
   SaslAuthenticate 0-2; SCRAM-SHA-256/512 against the SCRAM store, PLAIN
   checked by PBKDF2 against the same credentials; final nonce accepted if
   it ENDS with the server's, as Kafka does, since librdkafka <= 2.3 repeats
   its part), `--super-users`, `--acl-default` (deny by default with SASL),
   `--scram-user NAME:FILE` (StreamServer.addScramUser). ACLs are checked on
   every API as Kafka's authorizer does (table in stream/docs/operations.md),
   for `Header.principal`. Metrics (metrics.dovy): `--metrics HOST:PORT`,
   `/metrics` in Prometheus text, `StreamServer.metricsText()`. Orderly stop:
   SIGTERM -> `StreamServer.drain` (Raft transferLeader of every led group to
   a live voter) -> close -> db.close; a node stopped under 5,000 rec/s
   gave no producer error. Tests: security_test.dovy (broker suite 39/39);
   by hand confluent-kafka over SASL_PLAINTEXT and SASL_SSL, kcat (librdkafka
   2.3). Found and fixed in std: `TlsServerConfig.fromPem` (moved from
   Dovy-Cache), `http.Listening.close` wakes its accept loop. Found, NOT
   fixed (runtime/structured concurrency): `TaskScope.close()` cancelling a
   task while it awaits its own `async` children (an http `serve` that is
   shutting down) reports "deadlock: every fiber is waiting"; repro: spawn
   `listening.serve(router)` in a scope, `listening.close()`, then at once
   `scope.close()`; `join()` instead works. Not offered still: topic IDs
   (Fetch 13+, Produce 12+), KIP-890 txn v2, KIP-848, KIP-932, TLS and a
   secret on the cluster port (std/cluster: affects DB and cache too),
   mutual TLS, OAUTHBEARER.
   17 Dec evening (same thread): produce() proposes each partition's
   Append to its Raft group with `async` and awaits them together
   (`PendingAppend`, `produced`), was one after another; Dovy-DB's
   `writeTable` (memtable flush) now goes through the streaming
   `TableWriter` (1 MiB writes, block cache warmed in `endBlock`); the
   runtime's `dovy_rt_fiber_join` spins then `yield_thread`s while the
   finished fiber's carrier leaves its stack (its fiber-yield loop took
   LOCK 1.5M times a run). Rerun: 3 nodes 100 B 369k (57% of Kafka),
   1 KiB 37k (32%), acks=1 346k (46%), consume 1.33M (81%, machine
   variance: morning binary measures the same); 1 node 70/37/52/58%.
   Left on 3 nodes: per-partition fdatasync (~14% CPU, one file per
   group), thread wake-ups, copies (Raft log + DB WAL + table). Tools in
   the thread: A/B one case with two binaries alternately (3M records),
   perf from /usr/lib/linux-tools/*/perf, DOVY_RUNTIME_STATS=1 lock sites.
   Owner (17 Dec 18:47Z): do not mention on the site or in docs that Dovy
   loses to Kafka; the Kafka comparison chart and figures were taken off
   dovy-stream.html, ecosystem.html and stream/docs/status.md (raw data
   stays in bench/stream, bench/results). Perf against Kafka is this
   lane's top priority; publish a comparison again only once it wins.
   17 Dec 21Z: SharedLog (std/cluster/consensus/sharedlog.dovy): every
   Raft group of a node in one file `<raft>/shared.log`, synced once per
   round (RaftService dedupes DataSync by path), snapshots stay in
   group-N/, old per-group logs migrate on first open; group erase goes
   through `service.drop(g, erase = true)` (broker and cache no longer
   delete group dirs themselves). Test run/raft_shared_log.dovy. A/B:
   3 nodes 1 KiB +13%, 100 B within noise. LANE STOPPED here by the owner
   (token budget, 17 Dec 20:54Z). Next when resumed: thread wake-ups
   (futex ~20%: io threads for fsync, poller) and copies (Raft entry
   bytes copied into the DB WAL and tables). Release/mixed conformance was
   not run in full on this last round (only dev raft_* and the broker,
   cache, db/cluster, db/replica suites): CI on main covers it.
   **19 Dec (cloud thread "Finish 5.3: fiber switch cost").** perf on a
   3-node p100-all run (perf from apt `linux-tools-generic`, binary
   /usr/lib/linux-tools-6.8.0-*/perf; works as root in the container):
   2.5 cores busy, 53% idle carriers spinning, 24% `idle_main` = the 18 Dec
   `pool::spill` walking up to 256 KiB of free blocks per class every 2 ms
   (a cold pointer chase; 40% of a node once the spin was gone), and
   780k `epoll_wait`/s from spinners. The spin came from the 17 Dec night
   burst rule (BURST_UNTIL, for bench/ai): a broker starts tasks all the
   time, so every idle carrier spun to each burst's end. Fixed in
   fiber.rs/pool.rs: a carrier spins to a burst's end only while its burst
   spins' time mostly ends with a NEW TASK (`burst_found`/`burst_missed`,
   decay 1/64, retry 1/256 per spin, 4 ms credit); others spin as outside
   a burst (half-the-running cap, adaptive 2-50 us); socket polls while
   spinning at most every 5 us and one spinner at a time (SPIN_POLLING);
   `spill` backs off 2 ms -> 256 ms while it moves nothing. Things that
   did NOT work, measured: halving/doubling a burst budget, or a hit/miss
   count score, or "found within 100/200 us" (LM in bench/ai 15-40% slower
   or Stream still 27-47% spinning; LM and Stream burst spins both take
   100-400 us, what differs is what they find: LM new tasks 2/3 of the
   time, Stream 9%). Stats: DOVY_RUNTIME_STATS=1 now prints "spins that
   found nothing" (with time) and "socket polls while spinning". Results
   (bench/results/2026-12-19-stream-scheduler-linux-x64.md, raw
   bench/stream/raw/dovy-{1,3}-sched-*): 3 nodes p100-all 180k -> 300k,
   p1k-all 14k -> 40k, acks=1 178k -> 330k, consume 0.98M -> 1.47M, lat
   p50 54 -> 2 ms; 1 node within noise (medians -4 to -13%, ranges
   overlap); 1.25 cores busy instead of 2.5. bench/ai LM/MLP/CNN within
   noise (LM median 33.4 -> 34.8 ms, runs 31-39 both). Fast loop used:
   keep stream/server/target/release/dovy_stream.o and relink with
   `cc dovy_stream.o <target/release/build/dovy_cli-*/out/libdovy_runtime_crypto.a> -o X -Wl,--gc-sections -lm`
   after `cargo build --release -p dovy_cli` (40 s instead of 6 min);
   same for bench/ai (/tmp/.dovy-build/release/<name>.o with
   out/runtime/.../libdovy_runtime.a). Kafka 4.4.0 tools from
   archive.apache.org. Conformance: dev suite all passed; release subset
   (task, sync, channel, par, async, memory, lazy, raft, select, time).
   One 3-node "after" run.sh set stopped after a p1k-all with a 21 s stall
   (run.sh is set -e; logs lost); the rerun passed all 15 cases.
   20 Dec, the stalls found and fixed: `SharedLog` (one file per node for
   all its groups' Raft logs) rewrote itself synchronously in the Raft loop
   every ~3 s at load (150-800 ms, growing with the file, plus 46-255 ms
   freeing the old file's blocks on close); loop gaps up to 2.6 s gave
   elections, a node counted lost (topic create refused "replication
   factor 3 larger than available brokers: 2") and producer tails of
   6-21 s. Found with scratchpad stall.sh: 3 nodes with `--metrics`,
   a 1 s sampler of CPU and metrics, node logs kept. Now
   `sharedlog.dovy` rewrites in a task (`startRewrite`/`pollRewrite`/
   `swapRewrite`, `writeTaken`, `copyRange`): catch-up in 4 MiB parts,
   swap by rename-aside plus background remove (<= 9 ms), open recovers a
   half-done swap (test `run/raft_shared_log_rewrite`).
   `bench/results/2026-12-20-stream-raft-rewrite-linux-x64.md`: 3 nodes
   p1k-all 27.9k -> 40.6k, worst latency 20.7 s -> 2.6 s, acks=1 267k ->
   333k; 1 node unchanged. Broker suite 38/39: the failing one, sim replay
   (`simChaos(7)` twice in one process ends 11955 vs 11935 ms), fails the
   same with the old sharedlog and the old runtime, so it predates both;
   CI does not run the broker suite. Fixed 20 Dec: `clockWatch` kept one
   watch per node id in a process-wide `lazy let` and returned it for a
   later cluster with the same id, whose handler and sampling loop were
   never started (also a real bug for a node restarted in-process); a
   watch is now reused only while its cluster is open. Broker suite 39/39.
   Before each merge of this lane, also run the broker suite:
   `cd stream/broker && ../../target/release/dovy test` (needs
   `apt-get install -y librdkafka-dev`; ~1 min), with the raft and cluster
   conformance (`DOVY_CONFORMANCE_ONLY=raft,cluster`).
   20 Dec, copies (`bench/results/2026-12-20-stream-copies-linux-x64.md`):
   Raft log and WAL records framed in place (`frameBuffer`/`sealFrame` in
   filelog.dovy, `Wal.appendCommit`: 8 zero bytes, CRC-32C from seed
   0xDFB7EFED which makes them neutral, header written over; same file
   format), `FrameReader` and broker `Conn` read one ByteBuffer from an
   offset (they copied all that waited per frame/read). Profile: CPU per
   record -25%, memmove per record -31%; bench rates within this
   machine's spread. Copies left: `__string(bytes.toList())` in fs/net
   writes (needs a List<u8> runtime entry in both compilers),
   `Bytes.slice` copying, dovydb TableWriter, broker `placed`. Under load
   (3 nodes, 1.7 CPUs): 13k context switches/s, 18k futex/s, 700
   fdatasync/s.
   20 Dec, wake-ups and syncs
   (`bench/results/2026-12-20-stream-wakeups-linux-x64.md`): futex trace
   by caller: carrier park 71k, wake after unlock 49k, LOCK contention
   40k, ticker 27k, io_main 13k (of 241k per 8 s, 3 nodes). The ticker now
   lingers 100 ms (2 ms ticks) after busy queues instead of being woken
   via LOCK on every queue fill (`TICKER_LINGER`): ticker futex 27k ->
   21k, rates unchanged within noise. Syncs are already batched: one
   fdatasync of raft/shared.log per Raft round for all groups, ~245/s per
   node at 1.8 ms, so the loop waits ~40% of the time.
   20 Dec, sync pipelined (`bench/results/2026-12-20-stream-sync-pipeline-linux-x64.md`):
   service.dovy runs one sync at a time in a task (`SyncRun`,
   `startSync`/`endSync`, `ServiceCommand.Synced`); each round's replies,
   committed entries and reads wait in `SyncRun.held` for a sync started
   after its appends; leaders count their own log only up to
   `Raft.markDurable` (`durableLimit`, set by `RaftHost.durableLimit` when
   logs are files and `syncEntries`); replaced files are closed at the
   next `dataSync` (SharedLog swap, FileLog snapshot). Stop waits for the
   running sync and syncs inline once more. Broker suite 39/39 plus seeds
   20-39 keep every acknowledged record. 1 node 100 B +16%; 3 nodes flat
   (this 4-core machine is CPU-bound with Kafka's Java tools beside the
   brokers).
   20 Dec, global LOCK (`bench/results/2026-12-20-runtime-lock-sites-linux-x64.md`,
   DOVY_RUNTIME_STATS=1 on a 3-node run): 604k takes per node, 362 slow
   waits (130 ms), held 215 ms in all: not contended. Busiest sites
   shield 147k, catch_leave 96k, task_end_wait 67k (fast paths would save
   ~0.2% of a core; catch_leave could skip LOCK when the fiber has no live
   tasks and no failure, as the function above it does). The 40k
   lll_lock_wake in the futex trace are condvar waiters (park_locked,
   io_main) re-taking LOCK inside pthread_cond_wait: removing them needs
   per-carrier wait locks and a new lost-wakeup protocol; ~3-5% of a core
   per node, not measurable here, left for a quiet machine with bench/ai. Earlier list, for reference: thread
   wake-ups (futex in cond signal from `unlock`, the I/O thread for each
   fsync), memmove of Bytes copies (now the top symbol, ~18%), fsync.
   Docs: spec 10.4 and 11.1 status, roadmap Phase 7 performance row (5%,
   🔄), stream/docs/status.md (Kafka percentages removed per the owner's
   17 Dec rule). Site progress bars need no change (Phase 7 stays 20%).

9. **5.5 Dovy-UI** (cloud thread, 15 Dec; `ui/`). Before any code, an
   independent review and implementation design were written (project files
   `dovy/ui-design/01-spec-review.md`, 33 findings, and
   `02-implementation-design.md`, decisions D1-D10, build order M0-M10);
   every finding is applied to spec chapter 30 (commit 0910f82). Done in
   `ui/core` (package `ui`): the flat arena tree (56-byte records), scopes
   with rerun-with-skip, cursor reconciliation, keyed identity, `State`,
   `Derived`, effects, layout (Row, Column, Stack, Flow, Grid, Scroll,
   Split, Adaptive), focus by source order (FocusGroup, Tab.Single,
   arrow keys by structure, cells, restore rules, autofocus that never
   steals), commands and shortcuts, modal Dialog traps, `find`/handles/
   overrides/rules (spec 30.10), component tests (`render`, `expect`),
   lazy containers (`LazyColumn`, `LazyRow`, `LazyGrid`: anchor by key,
   focused item kept built, changed state retained, reach by index, key,
   cell or declared label), the display list and CPU reference
   rasterizer with PNG golden images (`toMatchGolden`, `dovy test
   --update-goldens`, images in `ui/core/goldens/`), themes, `provide`/
   `ambient`, `ErrorBoundary`; the router (routes as values, covered
   routes dehydrated with state and focus kept by identity), forms bound
   to a value with the 24.1 validation annotations (`form { }`,
   `FormField`, `submit`), the accessibility audit (labels, tap targets,
   contrast, Tab vs reading order), `animate()` on the window's clock
   (`screen.advance`, reduced motion). M2 step 2 done: a wrap block that
   reads `call.site` makes both compilers add a hidden last parameter
   `__dovy_site` to the wrapped function (wrap.rs / hir/wrap.dovy
   SITE_PARAM), filled at each call with FNV(caller name, callee name,
   k), k = count of earlier calls to the same callee text in the
   caller's declaration with if/match arms counted from the same number
   (check.rs site_walk / checker.dovy siteWalk), so `Mail`'s
   `MessageList` is one place in every `Adaptive` arm (spec 30.2).
   Tests: `cd ui/core && dovy test`. Bootstrap state: `@View` is a
   `target.wrap` annotation and the composer travels in a `ContextKey`;
   identity comes from `@CallSite` (built-ins) and `call.site` (own
   components). Before pushing ui code, run the selfhost tests: they
   compare the compiler in Dovy on `ui/core`. 16 Dec evening: standard
   controls (`controls.dovy`: Switch, Slider, RadioGroup, ProgressBar,
   Tabs, Link; one element kind K_CONTROL with a style byte), one input
   path (`input.dovy`: `InputEvent`, `Window.dispatch`, hit testing that
   stops at modals, `screen.tap`), and the Linux X11 shell
   `ui/shell-linux` (package `uishell`: Xlib + XTest via @Foreign,
   `openWindow`/`run`, `AppWindow.pump/screenshot`, a XTest `Driver`).
   Its application tests are `@Serial` and need a display: in the cloud
   `sudo apt-get install -y xvfb libx11-dev libxtst-dev`, `Xvfb :99 &`,
   `DISPLAY=:99 dovy test` in ui/shell-linux (they skip without one).
   Cross-package pitfall: `extend Window { }` members are not visible
   from another package, so shell-facing API is class members of
   Window (`send`, `drawn`, `frameCount`, `elementAt`). Roadmap 5.5 =
   23% then (row 4 shells 12%, row 6 40%). Also in: `Reach.Scroll`
   (query.dovy `reaching`, lazy.dovy `reachByScroll`; test actions use
   it by default), `window.clipboard` (trait `Clipboard`,
   `MemoryClipboard`; Mod+X/C/V in text fields) and the X11 clipboard
   (`ui/shell-linux/src/clipboard.dovy`, tested against `xclip`; apt
   xclip). 17 Dec (thread "Finish Dovy-UI", branch
   claude/project-thread-tdyptf): real text and a modern look. `ttf.dovy`
   reads TrueType (cmap 4/12, glyf simple+composite, hmtx, GPOS pair
   kerning incl. extension lookups, old kern); `raster.dovy` is an exact
   signed-area coverage rasterizer (Path: lines, quads, round rects,
   circles); `typeface.dovy` bundles Inter Regular/SemiBold (subset, OFL,
   `ui/core/fonts/`, embedded with `embedBytes`), caches glyph masks at
   quarter-pixel pens, `addFont` for other scripts, `textWidth` measures
   as drawn. New Ops: Text, Round, RoundStroke, Shadow, Polygon, Icon,
   Picture; `rasterize(scale)` for HiDPI. `editing.dovy`: caret,
   selection, IME composition, word moves, undo/redo, drag select,
   `TextArea`. `overlays.dovy`: `Select`, `MenuButton`/`MenuItem`/
   `MenuDivider` in popups (K_POPUP, laid out after the tree), tooltips
   (`Modifier.tooltip`, 500ms hover), `toast()`, `window.tick(d)`.
   `widgets.dovy`: Card, Divider, Badge, Avatar, Spinner, Icon (30
   `Icons`), Picture. `table.dovy`: `DataTable<T,K>` with `TableColumn`
   (sort by header, End align, selection, onOpen) over LazyColumn. Shell:
   scale from DOVY_UI_SCALE/GDK_SCALE/Xft.dpi, XIM input method, hover,
   caret blink, real clock. Embedded files may now come from anywhere in
   the source's package (nearest dovy.toml), so a dependency embeds its
   own assets (project.rs `embeds`, unit.dovy `embedLines`). Control
   style bytes: controls <7, popups 7-10, widgets 20-25, table 30-31.
   Then: `ui/examples/tasks` (a task tracker app, golden board.png), a
   bare `Spacer()` takes weight 1, Space types a space in fields, and the
   Windows shell `ui/shell-windows` (package `uishell`, same API: Win32 +
   GDI SetDIBitsToDevice, WndProc C callback into a `shared class` inbox
   with modifiers captured at send time, IMM composition, CF_UNICODETEXT
   clipboard, SendInput `Driver`). Test it under Wine: memory
   compiler-tools-state.md has the docker recipe (wine64 + Xvfb :5 in
   container u26); build with a dovy carrying the Windows runtime
   (`DOVY_RUNTIME_TARGETS=x86_64-pc-windows-gnu CARGO_TARGET_DIR=/tmp/tx`,
   apt gcc-mingw-w64-x86-64), `dovy test --target windows-x64-gnu
   --no-run`, then `wine64 uishell_test.exe` (4 pass).
   Roadmap 5.5 = 31%. Typed handles: both compilers declare, for each
   `@View fun F` (annotation recognised by its name, like @Builder), an
   empty class `F` with the types (collect.rs `declare_view_type` /
   collect.dovy `declareViewType`), kept in `view_types`; the function then
   takes the name in value positions and `func_views` maps it back, so `F`
   in a type position resolves to the class (test
   run/view_handle_type.dovy). ui: `byType<T>()` = byView(T.name),
   `ref<T>()` + `Modifier.ref(r)` (uses the element's id). Built-ins
   are marked `@Component` (a marker annotation both compilers also
   recognise), and `byType<TextField>()` matches them by kind/style or the
   `Modifier.component` tag (query.dovy `isBuiltin`).
   17 Dec late: `DatePicker` (datepicker.dovy, styles 11-14: a popup
   month, days are Role.Cell named by full date, today from
   `Instant.now()` in `TimeZone.system()`, so tests use `test.clock` +
   `test.env.set("TZ", "UTC")`), `NavigationRail`/`Chip`/`InputChip`/
   `IconButton` (navigation.dovy, styles 15-17; popup-range styles
   7..19 all dispatch through overlays.dovy popupKey/paint/measure),
   `toBeChecked`, strict `Query.setText/setValue/select`. Components that
   read colours while composing must read `w.themeState.value` (tracked),
   not `w.palette()` (peek), or a theme change leaves them stale.
   Tutorial 14 and docs/19 are real projects (`hotel`, `mail`) with
   `ui = { path = "../dovy/ui/core" }`; the tutorials test symlinks the
   repo as `dovy` beside them. A `@View` with 4+ params no longer warns
   about the generated args tuple (`in_generated_code` / `inGeneratedCode`).
   `expose { }` (30.2) done in both compilers: collect.rs `exposed_of`/
   `view_type_text`/`exposed_body` and compiler/src/hir/expose.dovy make
   the class `F` with closure fields, and the `$body` is re-parsed with
   the block opened and `__expose(__dovy_view_F(...))` at its end;
   prelude `ViewHandle`, `ViewType.fromHandle`, `__exposing`; ui Scope
   keeps the handle, `Handle.view<F>()`. Tests: run/view_expose,
   errors/view_expose, query_test.
   `modifier`/`key`/`ref` on every @View: wrap.rs / wrap.dovy add them
   (VIEW_PARAMS, defaults prelude `__noView*`, `__withView` sets
   `__viewArgs`); checker skips them for trailing lambdas; ui
   `rootModsOf`, `Window.rootMods` given to the first element emitted at
   the component's level. Test run/view_params, components_test.
   `provide(Theme.x) { }` restyles its subtree: emit records the provided
   State per element (`elTheme`), paint sets `paintTheme`.
   30.11 loop keys: check.rs `check_keyed`/`loop_walk`, checker.dovy
   `checkKeyed`/`loopWalk` (errors/view_key).
   AT-SPI (Linux screen readers): shell-linux/src/dbus.dovy (libdbus
   @Foreign, DBusWriter) and atspi.dovy (application root, one object per
   element named by Handle.key, Accessible/Component/Action/Text, focus
   events, empty Cache.GetItems); started by openWindow on both backends
   when AT_SPI_BUS_ADDRESS or org.a11y.Bus answers (DOVY_UI_ACCESSIBILITY=0
   turns it off). Window.rootElement/focusedElement/elementByKey in ui.
   Test: own dbus-daemon + at-spi2-registryd, pyatspi (python3.12 here)
   walks the tree and presses the button. Not yet in status.md/roadmap
   rows; not yet tested with Orca, focus events untested. ui/core tests
   SIGSEGV about 1 run in 10 on main too (flaky, not investigated).
   PAUSED 12-17 22:55Z at the user's ask.
   19 Dec (local session): the group root of 30.2 is in. A component
   given `modifier`/`ref` whose body emits several elements or none runs
   inside a `K_FRAGMENT` element (window.dovy `runBody`/`rootCount`,
   `Scope.grouped`); the shape is decided after a run and the body runs
   again once when it changes. Transparent groups (`FocusGroup` and
   fragments) now get the box covering their members after layout
   (layout.dovy `groupBoxes`, undone by `ungroupBoxes` before the next
   layout); before this, taps on anything inside a `FocusGroup` were
   lost, since its box was 0x0. Tests in components_test.dovy.
   19 Dec (cloud): the other compile-time checks of 30.11 are in, in
   both compilers, as one pass after the bodies (crates/dovy_hir/src/
   views.rs = compiler/src/check/views.dovy `viewChecks`, last in
   `after_bodies`/`afterBodies`). They key on annotations declared in
   ui/core/src/scope.dovy and matched by name (non-builtin defs):
   `@AmbientRead` (ambient), `@AmbientProvide` (provide), `@AmbientRoot`
   on the content parameter of `render` and of both shells' `openWindow`/
   `run`, `@AmbientDefault` (Theme), `@ChildOf("Row Column")` on
   `Modifier.weight` and `@ChildOf("Grid")` on `span`/`cellAt`,
   `@Container` on Row/Column/Stack/Flow/Box/Grid/Scroll/Lazy*.
   Ambient: requirements flow through every function (plain helpers too)
   to callers, cut by a `provide` lambda of that type, solved to a fixed
   point; a root lambda left with one is an error at the root call naming
   the smallest reader name. `ambient`/`provide` are reflective
   (`comptime if T.name`), so calls go to expansions: the pass maps them
   to `cx.reflect.expansions[f].template` / `ck.expansions` and takes T
   from the bindings. Child modifiers: the parent is the nearest enclosing
   `@Component`/`@View` call; only a `@Container` not named is an error.
   Rules and rejected options in spec/decisions.md (two 2026-12-19 rows),
   detail list under the 30.11 table. Tests: errors/view_ambient,
   errors/view_child_modifier (dovyc check gives the same text). The
   runtime test of a missing provider now passes content as a value.
   Left, in order: the rest
   of 30.11's compiler column (an unbounded child in a scroll where the
   types show it; inferred requirements shown by the IDE), Wayland rest
   (clipboard via wl_data_device, text-input-v3, fractional scale, own
   title bar for GNOME; shell-linux/src/wayland.dovy, test needs
   `weston --backend=headless --socket=wayland-dovy` with
   XDG_RUNTIME_DIR), UI Automation on Windows, the macOS shell, complex-script shaping (HarfBuzz-like),
   (`ui`/`uishell` are published since 25 Dec), then
   GPU rendering (needs hardware the cloud lacks).
   20 Dec (lane 8's thread, moved here from the Java library by the peer
   "Dovy ecosystem work", which asked for this order: responsive row,
   components row, renderer, shells, themes/`@Preview`/`ui.test`, then the
   web row): responsive layout is at 90%. `ui/core/src/device.dovy`:
   `Device` (@AmbientDefault value: size, PointerKind, hover, safeArea
   Insets, keyboard, textScale; `minTarget` 48 under touch) held in
   `Window.deviceState`, put in the root ambients in `start()`; shells and
   tests set it with `Window.setDevice` / `Screen.setDevice` (Window
   members, since `extend Window` is invisible to other packages).
   `layoutWindow` lays the root out inside the safe area and above the
   keyboard; buttons, checkboxes, menu items and the audit use
   `minTarget()`; Text sizes multiply by `textScale()`. Adaptive
   components: `NavigationBar` and `NavigationSuite` (navigation.dovy, by
   `sizeClassOf(device().width)`), `Dialog(fullScreenWhenCompact = true)`
   as a sheet (`isSheet` in layout.dovy, flat paint in render.dovy),
   popups as bottom sheets when `popupsAsSheets()` (touch and not
   expanded; overlays.dovy), `DataTable` rows as cards on compact (no
   header there, so no sorting on compact). Table tests now render at 640
   wide (table.png regenerated; table-cards.png new). Tests in
   device_test.dovy. Left in the row: the shells reporting pointer kind,
   insets, keyboard and text size. Row 1 is done (100%): the scroll
   check is part 3 of views.rs / check/views.dovy (`@Fills`, `@Bounds`,
   `@Scrolls("vertical")` reads a literal `vertical` argument, a
   non-literal axis is skipped), test errors/view_scroll; the solver's
   per-function requirements are kept in `Hir.ambient_requires` /
   `Checker.ambientRequires` and both LSPs give an inlay hint
   " needs ambient<T>" after the header (PARAM_LIST or RET_TYPE end);
   the add-type action only takes hints starting with ":". Tests:
   lsp.rs and selfhost_lsp.rs `the_ambient_values_a_function_needs*`.
   Renderer row 35%: ui/core/src/damage.dovy. `Window.drawn(scale)`
   (moved there from window.dovy) keeps `LastFrame` (image, ops, op
   keys); keys diffed as a multiset, damage = box of new and gone ops
   (`opBounds`, margins generous), redrawn with `Image.redraw` clipped
   to it; `lastFrameWork` says Kept / Partial / Whole. Exactness needed
   `Path.mask(..., imageW, imageH)`: coverage always accumulated from the
   image origin (a path's box always holds (0,0) because `close()` marks
   it), the clip only picks kept pixels; and `addClipped` splits lines at
   the box's edges. Goldens unchanged. Flake seen 1 in ~12 `dovy test`
   runs of ui/core: the runner aborts with "corrupted double-linked list"
   (a runtime heap bug, not reproducible on demand; a re-run passes).
   Found since: it needs parallel tests (`dovy test --jobs 1`: 0 of 15
   runs fail; default jobs: about 1 in 12, SIGABRT or SIGSEGV); `main`
   before this lane's work gave 0 of 10, so more rendering per test
   thread exposes it. Copying the glyph masks out of the `shared class
   FontSet` cache did not help (1 of 24), so suspect reference counts of
   values shared between threads (`static const` themes, `shared class`
   fonts) in the runtime. Use `--jobs 1` until the runtime lane fixes it.
   Row 6 68%: `@Preview` (ui/core/src/preview.dovy, a `Registry` filled
   by the annotation's `apply`; the entry's function is `shared () ->
   Unit`, a plain one is refused in a comptime registry); dark previews
   use `Window.setTheme`, since `provide` does not restyle the paper.
   Left there: previews shown by the IDE plugins (a `dovy` command that
   runs `writePreviews` is the likely path), live reload, the inspector.
   Renderer 40%: the glyph atlas (atlas.dovy: `GlyphAtlas` shelves,
   `Window.glyphQuads`, `Image.drawQuads` checks it pixel for pixel).
   Public members a shell or another package needs must be on the
   `Window` class itself (`drawn`, `lastFrameWork`, `partialFrames`,
   `glyphQuads` delegate to internal extension functions): `extend
   Window` members are invisible outside `ui`. The X11 shell sends only
   the damaged rows/box (`Image.bgraRows`); its tests need Xvfb plus
   libdbus-1-dev, libwayland-dev, libxkbcommon-dev and libxtst-dev
   (apt), run as `DISPLAY=:97 dovy test --jobs 1` after `Xvfb :97 &`.
   libxi-dev too since the shells report device facts.
   Responsive 94%: the shells set `Device` at open (`facts`,
   `pointersOf` over XInput 2 `XIQueryDevice` on X11, the seat's
   capability bits on Wayland, `GetSystemMetrics(SM_DIGITIZER /
   SM_MOUSEPRESENT)` and HKCU Accessibility `TextScaleFactor` on
   Windows). Windows: `dovy test --target windows-x64-gnu --no-run`
   builds (dovy with `DOVY_RUNTIME_TARGETS=x86_64-pc-windows-gnu` in its
   own `CARGO_TARGET_DIR`, apt gcc-mingw-w64-x86-64), but Wine 9 from apt
   aborts in this container on any exe, a C hello included ("free():
   invalid pointer"), so its new test is unrun. A device plugged in while
   the window is open is not seen yet (XI hierarchy events, WM_POINTER).
   Renderer 48%: shaping (ui/core/src/shape.dovy): `shape(text, weight)`
   gives `Shaped(face, glyph, kern, advance, blank)` left to right and is
   the one path of `textWidth`, `Image.glyphs` and `glyphQuadsOf`; text
   with no RTL/Arabic character takes the old per-character loop, so
   Latin pixels and goldens are unchanged. RTL lines: `bidiLevels`
   (UAX #9 subset) + `visualOrder` (L2) + `mirrored`; Arabic:
   `joiningOf` forms through `Font.substitute(g, "init"|"medi"|"fina"|
   "isol")` and `Font.ligature(glyphs, at, "rlig"|"liga")` (ttf.dovy,
   GSUB types 1, 4 and 7). Tests use fonts/test/DejaVuSans-ArabicHebrew.ttf
   (pyftsubset of DejaVu Sans, licence beside it). Left: GPOS mark
   positioning, carets/selection/hit-testing in RTL text (editing.dovy
   still measures logical prefixes), the paragraph direction from
   `Window.rtl` rather than the first strong letter, other complex
   scripts (Indic needs reordering GSUB).
   Row 6 72%: the inspector (ui/core/src/inspector.dovy; `Window.inspect`,
   `inspectAt`, `highlight`, `inspectJson`, `inspecting`, `onInspect`,
   `inspectedNode` on the class; pick mode runs first in
   `dispatchInside`). Left: the IDE side (plugins showing previews and
   the tree; a `dovy preview`/`dovy inspect` command would be the bridge),
   live reload, the performance targets.
   Web row 35% (ui/shell-web, package `uiweb`): `host.js` (embedded,
   served at /dovy-ui/host.js) draws frames (32-byte LE header + RGBA of
   the box) and keeps the semantic DOM layer from JSON `dom` messages
   (`DomDiff`: put/del ops, `order`, `focus`, `title`); page -> program
   JSON: down/move/up/wheel/key/text/compose/resize(w,h,dpr,touch,hover)/
   activate/focus. `domNodes(window)` maps `Window.inspect()` by role.
   `startWeb(title, port = 0, hashFrames)` returns `WebHost` (a plain
   class: a shared class method may not call `Listening.close`, which can
   park); the server runs on the host's own `TaskScope`, and `stop()`
   closes the listener, waits for `serve` to return (channel `done`),
   then closes the scope: closing the scope while `serve` still runs
   deadlocks (runtime cancel of nested tasks), and `_ = async {...}` is
   awaited at the end of its block, so it cannot detach a server. In
   tests, run a child process in `async` and keep the test fiber turning
   (as the AT-SPI test does). web_test's browser test needs node with
   playwright (present in the cloud image), else it skips. Left: the
   (done 22-23 Dec: WebGPU, the program as WebAssembly in the page, the
   1.5 MB budget, see WEB TARGET below) the DOM layer's scroll containers as one element moved
   by a transform (spec 30.7) are not done (every node is placed flat).
   Renderer 52%: frame pacing (ui/core/src/pacing.dovy `FramePacer`,
   `Window.moving`); the shells' `pump()` now runs tick + present only
   when the pacer's slot is due, so a test must wait for the frame
   (`until(app) { ... }`) rather than assume the pump that took the input
   drew it; `AppWindow.runFor(d)` runs the paced loop for a while. The
   runtime has no wait on a file descriptor, so input is still polled
   (4 ms steps).
   Heap crash of parallel ui/core tests (1 run in 12), fixed 20 Dec: the
   prelude's `ContextKey` kept plain values (`currentWindow`'s `Window`)
   in one shared map, whose buffer then had plain counts; one fiber's
   cycle collector walked it while other threads changed it, and a
   removed entry (the map keeps it until a later rebuild by any fiber)
   was let go on another thread. Values now sit in a one-field
   `ContextCell` cleared on the setting fiber (a constructor parameter
   is a field: a two-field cell held the value twice and still raced).
   Regression: conformance `run/context_plain_values.dovy` (fails 10/10
   on the old prelude). The checker now refuses the hole in general: a
   generic `shared class` given a non-shareable type is not shareable
   (`errors/shared_generic.dovy`, both compilers; prelude shared classes
   are `trusted`). Also: the LLVM backend's pool-slot asm is
   `sideeffect`. Debugging tools that worked: a load loop (two copies at
   once) to raise the rate, gdb `-batch` loops, and a temporary pool
   marker (write 0xDEADF00D at free, check at free and in the
   collector's `children`) that named the freed block.
   21 Dec: the main-branch failures fixed. selfhost_lower
   Badge.fromHandle: a view handle type's members now take the place of
   the @View function's name in both compilers (Rust `view_ats` beside
   builders/soas in collect.rs; dovyc `viewAts`/`viewEnds` read by
   `askedAt` in collected.dovy). DAP fiber count: not a compiler
   difference: a carrier with nothing else to run waits (cond_wait in
   `park_locked`) on the parked fiber's own stack, so that fiber has
   `off_cpu = false` and lldb shows it as the carrier's thread, not
   `fiber N`; selfhost_unit and debugger.rs now count `waitFor` frames on
   every thread. Shells (5.5 desktop row 30% -> 42%): `ContextMenu`
   (ui/core contextmenu.dovy; `InputEvent.ContextMenu`, Key.ContextMenu,
   F6-F12, Shift+F10), drops (`Modifier.onDrop`, `Dropped`,
   `InputEvent.DragOver/DragLeave/Drop`, `Window.takesDropAt`;
   dragdrop.dovy), file dialogs (`Window.fileDialogs: any FileDialogs`,
   `chooseFile/Files/Folder/SaveFile`, `FileChoice`,
   `ScriptedFileDialogs`; files.dovy). X11: button 3, XDND 5 in
   shell-linux/src/dnd.dovy (non-blocking; `DragSource` in driver.dovy
   plays a file manager from a second connection), portal FileChooser in
   shell-linux/src/files.dovy (test: dbus-daemon + python3.12 Gio fake
   portal; plain python3 here has no working gi). Wayland: BTN_RIGHT
   only; wl_data_device drops not yet. Windows: WM_RBUTTONUP, VK_APPS,
   WM_DROPFILES (shell32), GetOpenFileNameW/GetSaveFileNameW (comdlg32),
   SHBrowseForFolderW (+ole32 CoTaskMemFree); `Driver.rightClick`,
   `Driver.dropFiles` (posts a DROPFILES block); a new test builds with
   `DOVY_RUNTIME_TARGETS=x86_64-pc-windows-gnu CARGO_TARGET_DIR=/tmp/tx`
   and `dovy test --target windows-x64-gnu --no-run`, but Wine still
   aborts on any exe here. Gotchas: `@Foreign("Sym")` aliases of a
   symbol already declared fail codegen (DuplicateDefinition); members
   in `extend Window` are not visible from other packages, so shell-facing
   API goes in window.dovy. Web: `contextmenu`, drag events (file names
   only), F-keys; the Chromium test right-clicks and finds the menu.
   Windows UI Automation (21 Dec, ui/shell-windows/src/uia.dovy): COM
   objects built by hand (64-byte block: 6 vtable pointers, id at 48,
   refcount at 56) for IRawElementProviderSimple/Fragment/FragmentRoot,
   Invoke/Toggle/Value; `UiaTree` (shared class) copies the ui tree only
   once a client asked (WM_GETOBJECT with UiaRootObjectId); the pump
   syncs it and raises focus events. MinGW has no
   libuiautomationcore.a, so UiaReturnRawElementProvider etc. come from
   LoadLibraryW + GetProcAddress (a Ptr becomes a fn by writing it to a
   slot and reading it back as the @Convention(C) type). Its test walks
   the tree through the vtables and presses the button by Invoke; built
   and linked, never run (Wine aborts here). Shells row 50%.
   Arabic marks and RTL caret (21 Dec, ui/core shape.dovy, ttf.dovy
   `markOffset`, editing.dovy `sideways`): GPOS types 4/5/6 from the
   `mark`/`mkmk` features; `Shaped` carries dx/dy (font units, y up),
   first/count/attached; letter ligatures match over letters only (the
   fonts' IgnoreMarks), marks inside follow with their component.
   `charEdges`/`caretStops`/`caretNear`/`caretBeside`/`selectionSpans`
   drive the caret, clicks and selection; arrows move visually when the
   line needs shaping, plain LTR keeps the old logical path. The test
   font subset was re-cut with marks and GPOS (pyftsubset from the
   system DejaVuSans.ttf). DejaVu's marks are drawn pre-raised, so
   anchor offsets are small; test positions by pixels, not sign of dy.
   Not done: right-aligning RTL text in fields, Indic reordering.
   Live reload and previews (21 Dec): ui/core reload.dovy
   (`Window.saveState`/`restoreState`, `keepForReload` after each frame
   reads/writes the file in `DOVY_UI_STATE`; keys are
   `scopeIdentity:slotIndex` or `:k<key>`; only Int/i64/i32/f64/f32/Bool/
   String states, through closures set in `state<T>()` because `T.name`
   and reflective calls don't work inside a generic class's methods).
   `dovy run --watch` sets DOVY_UI_STATE to `<exe stem>.ui-state` beside
   the build (watchrun.rs and compiler/src/run.dovy, emptied on round 1).
   `dovy test --previews DIR` (Rust CLI only; dovyc has no such flag yet)
   adds a generated `<previews>` test calling `ui.writePreviews(DIR)`
   (no import inside package ui) and runs only it; test
   crates/dovy_cli/tests/ui_previews.rs; ui/examples/tasks has two
   @Preview functions. VS Code: editors/vscode/src/previews.ts, command
   `dovy.showPreviews` (webview, redraw on save; tsc and esbuild pass,
   the in-VS Code test was not extended since VS Code can't be fetched
   here). Not done: reloading changed functions in place (the spec's
   machine-code reuse), inspector tree in the IDEs.
   Wayland drops and clipboard (21 Dec, shell-linux/src/wldrop.dovy):
   wl_data_device_manager v3, offers' types, accept/set_actions on
   enter, receive into a non-blocking pipe read in `pump`; the selection
   is the clipboard (`WlClipboard`; copy = own wl_data_source,
   `lastSerial` from button/key/enter). set_actions/finish only on drag
   offers: Weston kills the client for them on selection offers.
   Headless Weston has NO seat: test with `apt-get install weston` and
   `DISPLAY=:99 weston --backend=x11 --socket=wayland-x11`
   (XDG_RUNTIME_DIR set). Weston's clipboard module copies every
   selection and re-offers only text/plain;charset=utf-8, so tests wait
   for an offer of their own type.
   IntelliJ previews (21 Dec): editors/intellij/.../preview/
   DovyPreviews.kt (tool window "Dovy Previews", action
   Dovy.ShowPreviews in Tools and the editor menu, light project service
   running `dovy test --previews` in a Task.Backgroundable, redraw on
   save); unit test DovyPreviewsTest. NOT compiled here: Gradle could
   not resolve plugins (Maven Central answered 429, then the proxy
   refused JetBrains' host). Build it on the Mac before the next plugin
   release.
   Web device facts (21 Dec): host.js reads env(safe-area-inset-*)
   through a hidden padded probe and the keyboard from visualViewport
   (touch only) and sends st/sr/sb/sl/kb with `resize`; web.dovy
   `deviceOf` builds the Device (unit test in web_test). Responsive row
   96%: only macOS and mobile left.
   Wayland input methods (21 Dec, shell-linux/src/wltext.dovy):
   zwp_text_input_v3 enabled from `pump` (syncTextInput) while entered
   and the focused element is editable, cursor rectangle = field box;
   preedit -> Compose, commit_string -> TextInput at `done`.
   delete_surrounding_text and set_surrounding_text not done. Weston
   has only text-input v1: test under sway (`apt-get install sway`,
   `WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
   sway -c conf`, socket wayland-1); the test is its own input method
   via input-method-v2 on a second connection. Sway tiles, so the
   "maps and shows" test compares with the configured size.
   The macOS shell is done on a Mac: see MACOS SHELL (23 Dec).
   IDE inspector tree (21 Dec): ui/core inspector.dovy keepForInspector
   (end of every frame, every 250 ms real time): writes inspectJson to
   $DOVY_UI_INSPECT when it changed, reads `<file>.select` (a handle
   key "index_gen") and highlights it. VS Code: src/inspector.ts +
   inspecttree.ts (pure, tested by scripts/test-inspector.mjs in npm
   test), view `dovy.inspector` in the Explorer, env set for terminals
   (environmentVariableCollection) and for `dovy run` tasks and debug.
   IntelliJ: inspector/DovyInspector.kt tool window polling the file,
   env added to RUN configurations; NOT compiled (Gradle blocked here).
   Waiting instead of polling (21 Dec): FramePacer.idleWait (next slot
   while moving, else idleStep 50 ms); shell-linux waitForInput polls
   the X/Wayland fd + AT-SPI bus fd (XPending first); Windows
   MsgWaitForMultipleObjects (built, not run: Wine aborts here).
   AppWindow.wakes counts loop wakes. reload_test's two tests that
   change the global `version` are @Serial now (they raced).
   Vulkan rasterizer (21 Dec, ui/vulkan, package uivulkan): needs
   `apt-get install mesa-vulkan-drivers libvulkan-dev glslang-tools`.
   Handles are u64, structs built with `Raw` at offsets printed from
   the headers (scratch C program with offsetof; sizes in comments of
   gpu.dovy calls). Step 1 done: Gpu.open, Target (RGBA8 image +
   readback buffer), clear/read. Step 2 done: Renderer (one pipeline,
   shaders/ui.vert+ui.frag, `shaders/build.sh` makes the committed
   .spv). Boxes: quads on edge()-rounded pixels, exact. Shapes: the CPU's
   own flattened lines (`Image.shapeLines`, new pub in ui/core) in a
   storage buffer; ui.frag computes per pixel the same signed-area sum
   in closed form (mean of clamp(edge - x)); f32 vs f64 gives <=1 level
   off on some pixels (shadows, icons). Clips = scissor batches
   (tested in step 3). Step 3 done: text = `textQuads` (new pub free
   fn in ui/core atlas.dovy) into Renderer.atlas (R8 1024^2, uploaded
   when generation/count change), kind 4; pictures shelf-packed each
   frame into a 2048^2 RGBA texture, kind 5, integer bilerp in the
   shader (exact). lavapipe's blend of translucent over colour is +-1
   level (fixed point), so those tests allow 1; on white it is exact.
   Not handled: atlas reset mid-frame. Step 4 done: ui/shell-linux has
   `uivulkan` as an optional dependency; `--features uivulkan` +
   DOVY_UI_RENDERER=vulkan makes AppWindow.gpu (src/gpu.dovy, @When
   both ways) draw whole frames on the GPU and read them back into the
   XImage / wl_shm buffer (`frameImage`, no damage rows); failures fall
   back to the CPU. `AppWindow.renderer` says which. Test: "with the GPU
   renderer..." (skips without the feature); the Wayland "maps and
   shows" test allows the GPU rounding when renderer == vulkan.
   Extension members of another package must be imported by name
   (`import ui.{displayList}`).
   Swapchain (done): Gpu enables VK_KHR_surface/xlib/wayland when the
   loader has them (`gpu.surfaces`) and VK_KHR_swapchain (`gpu.swapchains`).
   ui/vulkan/src/swapchain.dovy: Swapchain.xlib/.wayland, B8G8R8A8 or
   R8G8B8A8 UNORM, mailbox > immediate > FIFO, acquire with a fence,
   vkCmdBlitImage target -> image (same size, so a channel swap), present;
   OUT_OF_DATE/SUBOPTIMAL rebuild. Shell: GpuFrames.presentX11 /
   presentWayland (swapchain made at the first frame, tried once; any
   failure falls back to readback); DOVY_UI_PRESENT=readback or
   `g.direct = false` forces readback. On Wayland the swapchain owns
   attach/commit (the shell still sets buffer scale first); screenshot()
   returns the target's pixels when the last frame went direct. Tests:
   X11 direct + readback; Wayland test reads sway's screen with `grim`
   (apt-get install grim) at the window rect from `swaymsg -s
   $XDG_RUNTIME_DIR/sway-ipc.* -t get_tree`, asserts exact GPU pixels.
   GPU PLAN (peer order of 21 Dec; goals: UI speed + stability; keep a
   step only if it measurably wins in ui/bench):
   0 measure (done: ui/bench, package uibench, `FRAMES=20 dovy run
     --release`; Gpu.submissions/bytesUp/bytesDown counters; baseline
     in bench/PERF.md). 1 (done) one renderer interface: ui/core
     gpuframe.dovy GpuFrame (front: build(ops,w,h,scale) -> verts,
     lines, batches w/ GpuClip, pictures/pictureAt, atlas +
     atlasChanged/atlasUploaded), trait GpuBackend {beginFrame, upload,
     drawBatches, present}, drawFrame(); uivulkan Renderer implements it
     (Renderer.draw sets `current` target then drawFrame). Bench: no
     change (within 3%). Validation: apt-get install
     vulkan-validationlayers; ui/vulkan/validate.sh runs uivulkan +
     shell (--features uivulkan) with sync validation, fails on any
     message (found and fixed a RAW hazard: transition lacked
     COLOR_ATTACHMENT_READ). 2 (done) no CPU waits: Renderer.slots
     (FRAMES_IN_FLIGHT=2 FrameSlot: cmd, fence, acquire semaphore, set,
     vertices/lines/staging); beginFrame waits the slot's fence
     (Gpu.waitFence counts real blocks in gpu.waits), submitFrame resets
     the fence just before vkQueueSubmit (a failed frame leaves it
     signalled). Renderer.show(t, swapchain, ops, scale): acquireFor on
     the slot semaphore, recordCopy in the same command buffer,
     submitFrame(wait acquired, signal done[image], fence), queuePresent
     waits done[image]. Gpu.begin/submit (one-off + vkQueueWaitIdle) only
     for setup and Target.read/clear. Bench has "gpu at 60 Hz" + CPU
     waits; PERF.md entry. 3 (done) damage: GpuFrame.build(ops, w, h,
     scale, window) compares with the last display list
     (Window.damageBetween, extracted from drawnFrame; text sizes cached
     per window in damageTextSizes, which made the comparison ~0.3 ms
     instead of 2.5 ms), sets `damage` (pixel GpuClip, +-1 margin) or
     `kept`; skips ops outside except clips; more than half the frame ->
     whole; after 3 such frames in a row, 8 frames are not compared
     (`untracked`). Renderer clears only when damage == null, invalidates
     the frame when the target changes; drawFrame returns early when kept
     (nothing submitted or presented). Swapchain.queuePresent passes the
     box with VkPresentRegionsKHR when Gpu.incrementalPresent. Wayland
     CPU frames send wl_surface.damage_buffer (surface v>=4) with
     FrameWork.Partial; GPU frames full damage on the wl side (the WSI
     does its own). Bench passes the window. 4 (done) instances + shapes:
     GpuFrame.instances (GPU_INSTANCE_FLOATS=16: box x0 y0 x1 y1,
     colour, rect, params; Metal's layout), batches count instances;
     Vulkan binding input rate 1, vkCmdDraw(6, count, 0, first), ui.vert
     makes corners from gl_VertexIndex. Kind 6 = Round/RoundStroke (rect
     px, params radius, 6, outline width), kind 7 = Shadow (params radius,
     7, blur px, steps; colour alpha = each layer's). ui.frag roundCover:
     box overlap away from corners, the reference's own quad chords (n as
     Path.quadTo counts) only for pixels touching a corner square; pure
     SDF was off by up to 58 levels (reference flattens to 1/5 px). An
     outline wider than half the box still goes through lines (kind 3).
     Tolerance: shapes <= 1 level, shadows <= 2. GPU DEFAULT (done):
     vk.dovy entry points are `lazy let pX: FnX? = vulkanSymbol(...)`
     (dlopen libvulkan.so.1, no c-dependency), vulkanPresent(); Gpu.open
     checks it and driverDenied(name, vendor, device, driver) (built-in
     deniedDrivers() empty, DOVY_UI_GPU_DENY names/`vvvv:dddd`).
     shell-linux [features] default = ["uivulkan"]; gpuAsked() unless
     DOVY_UI_RENDERER=cpu. Suite checked: default (GPU), =cpu,
     --no-default-features, DOVY_UI_GPU_DENY=llvmpipe, and libvulkan
     hidden (`unshare -m` + bind /dev/null over libvulkan.so*: 22 pass,
     one note a window). Tests of the CPU path call onCpu(app).
     Step 6 DONE (21 Dec, merged): pictures kept in the texture between
     frames (Renderer.held, HeldPicture; Image.fingerprint pub), bulk
     memcpy copies (copyInto, __bufferHold), a VkPipelineCache on disk
     (pipelineCacheDir/Path, DOVY_UI_CACHE_DIR; lavapipe saves only the
     32-byte header, kept for real drivers). Dashboard: 4214 -> 13.8 KiB
     up a frame, thread 3.7 -> 0.4 ms (bench/PERF.md).
     Step 5 DONE (21 Dec, merged): scrolling as a layer. Window.scrollRuns
     (render.dovy paint: Clip..Unclip of K_SCROLL/K_LAZY), ui/core
     layer.dovy (moveOf votes the move from ops' anchors; scrollDamage:
     exposed strip + unmatched content + rest-of-frame ops reaching the
     container, where they are and moved, unless `even`), GpuFrame.canShift
     (set by the Vulkan renderer; DOVY_UI_GPU_LAYERS=0 off), .shift,
     .boxes (up to two boxes drawn apart), .shifted; renderer moveLayer
     (vkCmdCopyImage twice through `scratch`). Whole pixels only. List
     scroll: 161 -> 3.5 KiB up, 4K GPU work 36.7 -> 8.8 ms. No layer for
     animations: no translate/opacity modifier exists; add one with a
     moving layer if a modifier comes. Metal (Mac lane) does not use
     GpuFrame, so it is untouched. GPU PLAN complete except WebGPU (D3D12 done 22 Dec).
     Self-host (21 Dec): fixed the shell-linux signatures (dovyc's
     layoutOf now sets the root package's features), Ptr.prefetch inline
     in dovyc's codegen (selfhost_llvm IR order and ml_loader object),
     rtparts regenerated, selfhost_test's bench bytes/run updated to what
     both compilers count (3856 / 26728); quote_methods was already fixed
     on main (2aa2a65a). Fixed on main 22 Dec (13f3ac68): selfhost_unit
     bill of materials (the test's util function and app helper are
     @NoInline, so a release build keeps them and both compilers report
     `package util` / `program app`); conformance fused_kernels (MLIR's
     kernel uses libm tanh, Dovy's f32 lanes its own: within 2 ulp, so
     the test prints those f32 results rounded to 4 decimals, 80 ulp of
     margin). main's CI had failed at cargo fmt: formatted (ba739ecf).
     D3D12 DONE (22 Dec, ui/d3d12 package uid3d12): GpuBackend on
     Direct3D 12. d3d.dovy: LoadLibraryA/GetProcAddress (address written
     to a calloc'ed slot, read back as the @Convention(C) type, as
     vulkanSymbol does), COM calls `unsafe { let m =
     method(obj, SLOT).cast<FnX>().read()\n m(obj, ...) }` (a C fn value
     is callable only from a local; a generic reader is refused), slots
     and struct offsets printed by a mingw C program against the SDK
     headers. Methods returning a struct (GetCPU/GPUDescriptorHandle-
     ForHeapStart) take a hidden out pointer first. shaders/ui.hlsl is
     written by shaders/port.py from ui/vulkan/shaders/ui.frag +
     head.hlsl.in: rerun it after changing ui.frag. Wine's vkd3d HLSL
     compiler reads no StructuredBuffer/Buffer and asserts on const int
     arrays, so lines are an R32G32B32A32 texture 4096 wide and the
     corners come from SV_VertexID tests. One submission in flight (begin
     waits the fence); Target = default-heap RT texture + RTV heap +
     readback buffer (rows 256-aligned); swapchain FLIP_DISCARD RGBA8,
     the target copied into the back buffer. canShift via a scratch
     texture. d3d12_test.dovy = vulkan_test minus deny-list and
     pipeline cache: 9/9 under Wine, same bounds. Not done: two frames
     in flight, a pipeline library on disk, incremental present
     (Present1 dirty rects). Shell: ui/shell-windows/src/gpu.dovy
     (feature uid3d12 default, DOVY_UI_RENDERER=cpu|d3d12,
     DOVY_UI_PRESENT=readback), AppWindow.gpu/renderer, screenshot gives
     presentedPixels() after a swapchain frame; shell tests 10, all pass
     but test 9 (UI Automation walk: "no button in the tree" under Wine
     9, never run before; Wine's UIA client side may not support it,
     not investigated). WINE WORKS HERE: Wine 9 from apt aborts at
     start ("free(): invalid pointer") whenever TMPDIR is set, to any
     value. Run `env -u TMPDIR DISPLAY=:99 WINEPREFIX=<scratch>/wpfx
     WINEDEBUG=-all /usr/lib/wine/wine64 x.exe` (wine64 directly; the
     `wine` wrapper looks for wine32). The test runner's exit code is 0
     even when a test fails: grep its output for `fail N`. Windows
     dovy: DOVY_RUNTIME_TARGETS=x86_64-pc-windows-gnu
     CARGO_TARGET_DIR=/tmp/tx cargo build --release -p dovy_cli. Every
     Windows test noted elsewhere as "built, never run (Wine aborts)"
     can be run now.
     WEBGPU DONE (22 Dec, ui/shell-web gpu.dovy + gpu.wgsl + host.js):
     the page says `gpu: true` in its resize message when navigator.gpu
     gives a device; Tab.gpu = WebGpu (a GpuBackend whose present() writes
     the kind-2 message, header documented in host.js gpuFrame) and
     Tab.present sends it, then the DOM diff. host.js keeps `target`
     (rgba8unorm), draws batches with scissors, copies to the canvas.
     gpu.wgsl is a hand port of ui.vert/ui.frag (flat interpolation):
     change it with ui.frag. Headless Chromium here: WebGPU on SwiftShader
     with --enable-unsafe-webgpu on an http://localhost page (not
     about:blank), but the device is destroyed at the first frame shown
     on a webgpu canvas (configure alone is fine), so the test uses
     ?present=readback (target read back, putImageData) and checks the
     fallback: device lost -> new canvas, {t:"gpu"} to the program, pixel
     frames. WebStats.gpuReferences keeps the reference frames of the
     last 16 GPU frames (hashFrames only); the scroll move on the page is
     browser-tested (WebStats.gpuMoves). The atlas goes as rows: header
     slot 8 = rows sent, slot 17 = first row; WebGpu keeps the page's
     atlas generation and the shelf top last sent (a few rows per new
     glyph instead of 1 MB).
     SHARED CHANGE (22 Dec, ui/core atlas.dovy): GlyphAtlas.shelfTop and
     .filledTo getters (read-only, nothing else uses them yet).
     THEMES (22 Dec): Window.setTheme (and currentTheme) moved from an
     `extend Window` in theme.dovy into the class: extension members are
     not visible to other packages, so programs could not call it. Same
     trap for any new public Window member. ui/core/src/theme_dark_test
     + goldens/theme-dark.png; shell-linux test checks X pixels on dark.
     Linux X window: background pixmap None (no white flash on resize).
     LIVE RELOAD OF FUNCTIONS (22 Dec): crates/dovy_cli/src/hot.rs +
     watchrun.rs; dovy_codegen::Hot {Off, Exports, Patch{n, imports}}
     (Cranelift only; mixed @Optimize builds are off while hot); the
     program side is ui/core/src/hotpatch.dovy (Window.takePatches,
     hotWatched; shell-linux pump calls it, waits at most 200 ms). Only
     for units with package `ui` (dovyc's watch has no hot mode, and the
     selfhost_unit watch comparison needs plain programs unchanged).
     Since the second pass: no code is written. Every function of a hot
     exe (and of a patch) has an exported 8-byte slot `<sym>$slot` and
     starts by calling what it holds when non-null (Cranelift, FnGen::run);
     hotpatch.dovy writes the patch's address into the slots
     (Window.hotSlots keeps, per replaced function, the exe's slot and each
     earlier patch's, all rewritten by a later patch). So Linux any arch
     and macOS (dlsym RTLD_DEFAULT=-2, patch linked with -undefined
     dynamic_lookup) are on in hot::supported(); run on a Mac 23 Dec.
     The program writes `0 ready` to <exe>.ui-hot-done at its first
     takePatches; without it the watch restarts at once (no 3 s wait), so
     a shell that never calls takePatches costs nothing. ui/shell-macos's
     pump now calls `ui.takePatches()` and waitForInput caps its wait at
     200 ms while `ui.hotWatched` (22 Dec, written from the UI lane at the
     coordinator's request, as shell-linux does): it type-checks and the
     shell's Linux tests pass. VERIFIED ON A MAC 23 Dec by
     `ui/shell-macos/reload-check.sh` (two edits, same pid);
     crates/dovy_cli/tests/hot_reload.rs still not run on macOS. WINDOWS (windows-*-gnu
     only): exe linked with -Wl,--export-all-symbols; hot.rs
     link_windows_patch reads the running exe's exports and the patch
     object's undefined names (object crate), writes a .def with
     LIBRARY "<live exe name, hot.run1.exe>", llvm-dlltool makes the
     implib, clang/lld links the DLL (data via pseudo-relocs). The watch
     runs cross programs under test::runner_program (DOVY_TEST_RUNNER),
     paths given as Z:\... under wine (watchrun for_program). Test:
     DOVY_RUNTIME_TARGETS=x86_64-pc-windows-gnu CARGO_TARGET_DIR=/tmp/tx
     cargo test --release -p dovy_cli --test hot_reload (the wine test
     skips without that env). MSVC-linked programs: off (link.exe has no
     data auto-import; would need __imp_ loads in codegen + a /DEF).
     Fixed on the way: watchrun's run copy on Windows was named hot.exe
     itself (set_extension replaced .runN), so a restart deleted the
     new build. DOVY_HOT=0 turns it off.
     WAYLAND FRACTIONAL SCALE + OWN TITLE BAR (22 Dec): wayland.dovy binds
     wp_fractional_scale_manager_v1 + wp_viewporter; preferred_scale/120
     sets app.scale unless fixed (scale arg or DOVY_UI_SCALE); present
     sets the viewport destination (sizeSurface) instead of
     buffer_scale. Pointer coordinates are no longer divided by scale
     (surface-local = dp; the old division was wrong at scale 2). No
     zxdg_decoration_manager -> ui.drawTitleBar (core titlebar.dovy,
     WindowAction, Icons.Maximize added) and Wayland.windowAction;
     Backend.Auto no longer falls back to XWayland for that. Tests:
     sway headless (`WLR_BACKENDS=headless WLR_RENDERER=pixman sway`,
     scale set by swaymsg in the test) and weston --backend=headless.
     X11 EMBEDDING (22 Dec, shell-linux embed.dovy): openWindow(parent=)
     / DOVY_UI_PARENT creates the X window under that parent (Wayland
     skipped then); AppWindow.embedNative(xid, id) reparents a foreign
     window and placeNatives() (after present in pump) moves/maps it over
     byId(id)'s bounds, unmaps when gone. Not done: XEmbed protocol
     messages (focus handoff), Windows/macOS embedding.
     BOOK GAPS QUEUE (22 Dec, from the Dovy books vs 0.4.0): (1) done in
     dovy: inject::profile() = --profile, DOVY_PROFILE, [inject] profile,
     then `dev` for run/test (set_command_profile); the fingerprint
     includes it; run/watch pass it to the program as DOVY_PROFILE
     (tests/cache.rs a_change_of_profile_builds_again). dovyc still builds
     its graph with no profile (hir/inject.dovy bindings(null)).
     (2) Signal glitch: seq.dovy readers/roots, SignalHub, run/signal_glitch.
     (3) `use` of @MustConsume checked like `let` unless the type's close
     is @Consumes (consume.rs + check/consume.dovy). (4) List.swap; `&xs[i]`
     and `&obj.field` inout via check.rs inout_copy (temps + store-back);
     dovyc reports the same errors, then leaves the body unported. (5)
     Result.map/mapErr/andThen/err/context, trait From + __errFrom for `?`,
     lambda hint with the known part of a Result (Infer::known_part). (6)
     groupBy/partition/distinct(By)/chunked/windowed/associate(By/With),
     Map.mapValues in prelude. (7) help texts say `.ok()?`; orFail via
     __orFailError/__orFailShown (message: error; causes). (8) warning for
     "$user.name" when user has a field name (check.rs
     member_after_interp, checker.dovy memberAfterInterp; test also in
     tests/warnings). (9) defaults reading earlier params: the $default
     fn takes the earlier params (collect.rs earlier_params), calls give
     them via check.rs dependent_defaults (dovyc dependentDefaults,
     through finishCall's inoutPre/inoutPost wrapper, which also carries
     inoutCopy for &xs[i] and &obj.field). Lambda as trait:
     derive.rs lambda_impl_decl / derive.dovy lambdaImplText make a hidden
     `class __Lambda_T` per single-method trait, prelude included, parents
     allowed (an incomplete class is dropped quietly); check.rs
     lambda_as_trait / checker.dovy lambdaAsTrait wrap the lambda. Not for
     a required mut fun (any cannot call it) or Self. A no-parameter
     lambda is `{ -> ... }`: a bare block stays a block. TRAITS WITH
     FIELDS DONE (both compilers; see the lanes list, 5.3). (10) benches/ is test code
     (project.rs, test.rs, doc.rs, fmt.rs + dovyc project/test/unit);
     main(): Result<Unit, String> prints e not e.message (collect.rs
     entry_of + hir/collect.dovy); memory SQL: aggregates inside
     expressions (coalesce(sum(n), 0)) via hasAggregate/aggregatesComputed.
     BOOK GAPS 2 (22 Dec, peer queue): done: linear groupBy, orElse with
     a lambda (__orElseWith), main prints error causes (__errorChain),
     From in the ? help, #!/usr/bin/env dovy (main.rs script_argv: a
     .dovy first runs it; words after a #! file get a -- unless the first
     starts with -), spec 31.3 says top-level runs on script.run(inputs),
     dovy serve template lines (mapLines in one pass; {% ending its line;
     cache "dovy-template 2"), --from-php SELECT after a newline, compileAs
     lines (worker sends "line"; Diagnostic without line prints no :0),
     <name>ScriptApi with an unshareable impl refused at the call
     (reflect.rs/.dovy), computed page import message, script worker
     found beside the program or on PATH, TLS 1.3 CertificateRequest
     (MySQL 8.4), assertFails/assertNear (assertions.dovy), assert shows
     values of Results/lists/value types (explained_assert/shownPlain),
     @PublicApiOnly (Cx.public_only / collected.publicOnly). LEFT:
     sleep(1h) in a test on test.clock should auto-advance only for the
     test's own fiber (needs a fiber identity the runtime does not expose;
     auto-advance from any fiber breaks clock.advance tests);
     assertSnapshot and assertNear for tensors; a page declaring a class
     goes to the full engine, whose generated API code names stage 1's
     `Any` (page.dovy writeEscaped etc.) and fails "unknown type Any".
     (That last one is done in BOOK GAPS 3.)
     BOOK GAPS 3 (22 Dec, peer queue): done: `dovy serve --init-cgi DIR
     [--keep-php] [--force]` writes the shared-hosting .htaccess deny-list
     (hosting/serve/src/htaccess.dovy, HTACCESS_MARK "deny-list v1");
     --check warns when a site with cgi-bin/ has none or another; the
     demo, tutorial 16, docs 26/27 and site/dovy-vs-php.html show the
     generated rules (checked against a local Apache 2.4 + mod_php: the
     old snippet served .dhtml sources, .env, .bak, .sqlite). Pushing
     hosting/serve redeploys dovy.cc/demo through pilot-serve with the
     new .htaccess. setCookie HttpOnly / setScriptCookie the opt-out
     (docs only, code already so). Unused-value warning on expression
     statements written as an operator/literal/name (check.rs
     unused_value, checker.dovy unusedValue; spec 1.7). Isolation marked
     not built in spec 31. Full engine types `Any` (full.dovy
     wholeParams/wholeType: Any param -> type parameter, else
     json.JsonValue). dovy-serve main prints errors without its own
     trace; singular counts. test.database() / apply run upSection only.
     assertFails takes () -> Unit. Articles: "a `Unit`" (vowel-sound rule
     in check.rs starts_with_vowel_sound, pattern.dovy vowelSound,
     foreign.dovy). sumOf stays Int (fusion depends on it); docs give
     map { }.sum() for floats. PRE-EXISTING, not ours: build.rs
     committed_lock_files fails on db/bench/dovy.lock (a /Users/ path).
     BENCH BYTES (22 Dec): selfhost_test compares bench bytes/run within 5%
     (same_bytes): blocks past the pool's classes are counted at
     malloc_usable_size (pool.rs realloc), which follows heap state.
     BARE WINDOW MEMORY (22 Dec, second pass): shell-linux has no XImage
     buffer of its own (putRows wraps the frame bytes in an XImage per
     call) and libdbus is dlopen'ed lazily (dbus.dovy wrappers; atspi
     a11yAddress skips it with no DBUS_SESSION_BUS_ADDRESS and no
     $XDG_RUNTIME_DIR/bus). Empty window 17.3 -> 13.7 MB. METAL GOLDEN
     TEST: done 23 Dec (ui/metal/goldens/window.png).
     PERFORMANCE TARGETS (22 Dec, ui/targets): `python3 ui/targets/run.py`
     (DISPLAY=:99, Xvfb) rebuilds, measures, writes results/<date>-linux-x64.
     13/15 met on the first VM; 11/15 on a slower one later the same day
     (the scrolling p99 rows, machine-bound: the earlier commit gives 15-18
     ms there too). Linux shell: first frame on the CPU, GPU opens at the next
     pump (AppWindow.gpuLater); no /dev/dri/renderD* and no /dev/nvidiactl
     -> CPU renderer unless DOVY_UI_RENDERER=vulkan (DOVY_UI_GPU_NODES for
     tests). NOT MET, owners outside this lane: the runtime's pool refill
     takes and touches a 4 MB chunk at the first allocation (performance
     lane, crates/dovy_runtime pool.rs: a smaller first chunk would cut
     4 MB from every program); 1.9 MB of .data.rel.ro relocated at start
     (compiler/linker: a non-PIE link would leave it clean). Inspector:
     InspectNode.runs/states/redraws (Scope.runs, Scope.bornAt; no arena
     column, the record stays 56 B). TextProps is a value now; GlyphAtlas
     pixels empty until the first glyph (back ends copy only after count
     or generation changed, Metal included).
     D3D12 TWO FRAMES IN FLIGHT (22 Dec): Gpu.allocators[2] + slotFence,
     Gpu.slot flips in begin() (waits for slotFence[slot] only); idle()
     still waits for everything (read, close). Renderer.uploads[2]
     (Uploads: vertices + 3 staging buffers), `up` = the slot's set. Any
     new CPU-written buffer must go in Uploads too.
     WINDOWS SHELL UNDER WINE: 10/10 now (22 Dec): the UIA test's nameOf
     called slot 4 (GetPatternProvider) instead of 5 (GetPropertyValue);
     the shell's own table was right.
     WEBGL 2 DONE (22 Dec, gl.vert + gl.frag): openGpu() tries WebGPU,
     then WebGL 2 (`?renderer=webgl` forces it). gl.frag is GENERATED from
     ui/vulkan/shaders/ui.frag by ui/shell-web/shaders/port_gl.py: rerun
     it after changing ui.frag (gpu.wgsl is still a hand port). Vulkan
     clip space in gl.vert, so target row 0 = top; canvas gets a flipped
     blit. Headless Chromium shows WebGL canvases fine (unlike WebGPU):
     the tests compare a screenshot of the canvas with readGpu().
     A pixel frame arriving while a GPU holds the canvas calls lostGpu.
     SHARED CHANGE (22 Dec, ui/core input.dovy): a Wheel over a list or a
     scroll view now does `repaints += 1` after buildNow(), so paintCount
     moves and shells that wait for it (the web Tab) draw the scroll;
     before, a wheel scrolled the tree but no frame went out until the
     next event. Test: lazy_test.dovy "a wheel over a list scrolls it...".
     SHARED RENDERER CHANGES (22 Dec): an Android lane is starting
     (ui/shell-android, the Gradle plugin, touch, safe areas) and owns the
     mobile row's Android part. Changes to ui/core gpuframe.dovy,
     GpuBackend or the instance layout (GPU_INSTANCE_FLOATS=16) are kept
     small and announced here first; the D3D12 back end changed none of
     them.
     WEB TARGET (23 Dec, branch claude/ui-web-shell-f09b28): the program
     runs in the page. `dovy build --target wasm32-web`, in both
     compilers since 26 Dec (dovyc: `codegen/wasm.dovy`,
     `driver/web.dovy`, copies of the loader in `driver/web/`). Pieces: `dovy_codegen_llvm/src/
     wasm.rs`, a text pass over the finished IR: every `ptr` value is an
     i64 (the 64-bit layouts stay), C and the page get i32; a Dovy
     function's or `dovy_rt_*`'s pointer is i64 on both sides, so a new
     runtime function takes its pointers as `W` (u64) in
     `crates/dovy_runtime_web` (its own crate and lock file; `half.rs`
     and `search.rs` are shared by `#[path]`, hence `StrOut`). A size_t
     argument of a C function is narrowed by the `SIZED` table. A new
     runtime function also needs `python3 compiler/tools/components.py`,
     and `--test web` shows it only in a build with
     `DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown` (else it is skipped). Fibers
     are JavaScript Promise Integration, `TURN` = 2 ms; without it a
     task runs where it is awaited. `loader.js` runs `host.js`, which the
     program carries (`dovy_page_script`); `page.dovy` is the program's
     side (`uiweb.run`), `PageLink` in `web.dovy` what both links share.
     Build `dovy` with DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown and
     DOVY_RUNTIME_CARGO=<a rustup cargo with that target>; Homebrew's
     has no wasm std. wasm-ld: `brew install lld` or DOVY_WASM_LD.
     Test: `cargo test --release -p dovy_cli --test web` (skips, saying
     why, without the runtime, wasm-ld, Node 22 or Chrome; on a Mac it
     uses WebKit too, by `tests/web/webkit.swift`, a window with no
     Promise Integration, which Safari 27 has; Node 26 for
     the programs that wait; DOVY_WEB_REQUIRED=1 makes a skip a failure).
     CI runs it in the "cross builds from linux-x64" job (main and runs
     started by hand). Releases after 0.5.0 carry the runtime
     (release.yml, build-musl.sh; 24 Dec); 0.5.0's binaries do not.
     26 Dec: `wasm32-wasi` is the same runtime built for wasip2 but
     importing WASI preview 1 (`wasi.rs`, `host.rs` `mod system`), one
     stack, waits nested (`nest` in `fiber.rs`); test `--test wasi`,
     run by Node (`tests/web/wasi.mjs`); dovyc's is `--test
     selfhost_wasm`. `std/browser` is the page's JavaScript (`page()` in
     `loader.js`; an operation's number is its place in the table there
     and a constant in `browser.dovy`). `--prerender` runs the native
     program with DOVY_PRERENDER. On main since 27 Dec, both rows
     tested (`--test web --test wasi --test selfhost_wasm`, `dovy test` in
     `ui/shell-web`). On WASI a task that never ends starves the one below
     it on the stack, and `lazy_let` (many tasks waiting for one that
     sleeps) fails with the message about turns: neither is in the list of
     `wasi.rs`. The same crate serves the boards: `host.rs` and `board.rs`
     must offer the same functions (`SLEEPS`, `sleep_until`, `alarm`); no
     thumb target is installed on the Mac, so CI alone builds that one. A text
     field of the page holds the program's text and caret (`told`, `sync`
     in `host.js`, `fieldState` in `web.dovy`): iOS's accents delete and
     type again, so emptying it loses letters. Left: typed bindings, `import js`,
     components, taking turns on WASI, traces, C libraries, workers.
     Known not to pass on wasm: `catch_failure` (the trace has only the
     raise's place), `float_math` (no `lgamma`), `fs_lock` (no files). Was: one renderer interface (front: batching,
     damage, layers, atlas, caches; back end: begin frame, upload, draw
     batches, present) shared by Vulkan/Metal/WebGPU. 2 no CPU waits:
     swapchain (done) + one submission per frame, 2 frames in flight on
     fences, no vkQueueWaitIdle. 3 damage: redraw only damaged rects,
     wl_surface.damage_buffer, VK_KHR_incremental_present. 4 shapes by
     distance formulas as instanced quads (tolerance 1-2 levels, edge
     loop only for paths). 5 layers for scroll/animated subtrees. 6
     persistent mapped buffers + VkPipelineCache on disk.
   Rules: any Vulkan error/lost device -> CPU for that window, one note,
   no crash; tests with validation layers on lavapipe, fail on any
   message; a driver deny-list hook; GPU opt-in until step 4 passes the
   bench and the shell suite on all 4 display setups, then default.
   (`import ui.{displayList}`). Next for Vulkan: a swapchain
   (VK_KHR_wayland_surface / xlib_surface) instead of readback.
   Metal rasterizer + macOS shell (21 Dec, ui/metal package uimetal,
   ui/shell-macos package uishellmac, ui/examples/hello-mac): Metal,
   AppKit, QuartzCore, CoreGraphics and libobjc are dlopen'ed; every
   message is objc_msgSend cast to a @Convention(C) type (objc.dovy;
   structs <= 4 doubles pass as f64 args/@Layout(C) returns, bigger ones
   by pointer: arm64 only, Intel Macs get CPU). No offline Metal compiler
   here (`xcodebuild -downloadComponent MetalToolchain` not run), so
   shaders/ui.metal compiles at start and the pipeline goes into an
   MTLBinaryArchive in ~/Library/Caches/dovy-ui. frame.dovy is the API-free
   half (instances, lines, batches, pictures) to move behind the shared
   renderer interface when that lands. 2 frames in flight on an
   MTLSharedEvent, CPU waits only on frame n-2. Tests: `cd ui/metal &&
   MTL_DEBUG_LAYER=1 dovy test` (7 pass; text/pictures/clips exact, shapes
   <=1 level). Tests run off the main thread (sometimes on it), so the
   window is checked by `ui/shell-macos/check.sh` (opens hello-mac with
   Metal + validation, compares its frame). Not done: real-input
   test; Retina run (only checked on a 1x display); SDF shapes (kept the reference's lines to
   match it).
   MACOS SHELL (23 Dec, ui/shell-macos, branch claude/ui-macos-shell):
   native.dovy makes the Objective-C classes DovyView (the view: input,
   NSTextInputClient, drags), DovySurface (the layer under it) and
   DovyElement (one per accessible element, answering live by handle key);
   their methods are C functions that find the window through the
   `current` ContextKey, so whatever calls the shell from outside a pump
   goes through `AppWindow.inside { }`. A callback for another Dovy window
   than the one pumping answers empty. Menus are rebuilt when the frame or
   the focus changes, since commands depend on the focus. TextModel
   (UTF-16 offsets) moved from shell-ios to ui/core. CHECK: `DOVY=<dovy>
   ui/shell-macos/check.sh` (hello-mac, then the program check/ on the CPU
   and Metal, about 20 s; DOVY_CHECK_ONLY=menus,drag for some parts) and
   reload-check.sh. The checks use DOVY_UI_ACTIVATE=0 (the window never
   takes the focus), DOVY_UI_PASTEBOARD (a pasteboard of their own, never
   the person's) and a temporary folder; no privacy permission. An
   unfocused window has no NSTextInputContext, so the checks activate the
   view's by hand: without it key bindings and dead keys go nowhere.
   Core changes with it: Modifier.onDrag, Command.menu,
   Window.availableCommands/runCommand, pressKey answers whether it was
   used, and a state only a field shows is drawn again when the program
   writes it (noticeWrites; it was missed on every shell).
   Left: real keyboard and mouse, VoiceOver and a real drag to another
   program (the last two need a person or the Accessibility permission); a
   Retina screen; a notch in full screen; "Tab visits controls only when
   keyboard navigation is on" (30.9) is not followed; context menus are
   the core's own, not NSMenu; the clipboard is text, as the core's.
   iOS readiness (21 Dec): ui/metal uses only APIs macOS and iOS share:
   shared storage (managed path removed), private/memoryless for
   transients (`Renderer.transientTexture`, memoryless on every Apple GPU,
   store action DontCare; no MSAA or layer intermediates exist yet),
   `Gpu.maxTextureSide` (8192, 16384 from Apple3) clamps targets and
   drawables, `Surface.fromLayer` takes a UIView's own CAMetalLayer
   (`attach` is the NSView path), `Renderer.suspend/resume` (nothing
   committed in the background, in-flight frames finished) and `trim`
   (memory warning: frame buffers and picture textures freed, atlas kept);
   tests in metal_test.dovy, which also pass in the iOS Simulator
   (`ui/metal/sim-test.sh`; the Simulator's Metal asserts on binary
   archives, so `openArchive` skips them when SIMULATOR_UDID is set).

   The macOS shell draws with Metal by default (28 December);
   `DOVY_UI_RENDERER=cpu` keeps the CPU for a run, and a Mac where Metal
   does not start falls back to it. `AppWindow` paces at the screen's
   `maximumFramesPerSecond` with Metal, at 60 on the CPU. Memory, hello-mac
   (release, 520x320, 1x): about 35 MB settled against 24 on the CPU, and
   about 124 MB for the first second. That start is the system's Metal
   driver: a Swift window that only clears a CAMetalLayer has the same
   85 MB of "owned unmapped (graphics)" (107 MB in all, then 21), and a
   command queue of 2 buffers instead of 64 does not change it.

   iOS (21 Dec). Targets `ios-arm64` (aarch64-apple-ios) and
   `ios-arm64-sim` (aarch64-apple-ios-sim), `os == "ios"` in `@When`
   (both compilers' lists). Linking uses Xcode's clang (`xcrun --sdk
   iphoneos|iphonesimulator -f clang`, `-isysroot` the SDK, triple
   `arm64-apple-ios16.0[-simulator]`), no lld. The runtimes for these
   targets need Rust's iOS std, which Homebrew's rust (first on PATH, it
   builds the CLI) lacks: build the CLI with
   `DOVY_RUNTIME_TARGETS=aarch64-apple-ios-sim,aarch64-apple-ios
   DOVY_RUNTIME_CARGO=~/.rustup/toolchains/1.99.1-aarch64-apple-darwin/bin/cargo
   cargo build -p dovy_cli --bin dovy` (rustup has the iOS targets
   installed; build.rs sets RUSTC next to that cargo). Test:
   `crates/dovy_cli/tests/ios.rs` builds hello world for the Simulator,
   checks the Mach-O platform and runs it with `xcrun simctl spawn` on a
   booted simulator (boots one with DOVY_TEST_SIMULATOR=1).
   The iOS shell (`ui/shell-ios`, package uishellios): `run(title, ready)
   { content }` builds the window, then calls UIApplicationMain inside
   `current.with(window)`: ContextKey is the one shared type that may hold
   a non-shared object, and UIKit's calls (C functions registered as
   methods of classes made at run time: DovyAppDelegate,
   DovySceneDelegate, DovyView with +layerClass CAMetalLayer) run as the
   fiber that called UIApplicationMain, so `current.get()` finds the
   window. Do not pump the run loop yourself from inside a callback:
   CADisplayLink does not fire there. Two traps found: the display link
   must be added in CoreFoundation's own kCFRunLoopCommonModes (dlsym'd;
   an NSString with the same text never fires, modes are compared by
   address), and the screen's scale comes from UIScreen (the view says 1
   before it is in a window). Frames on CADisplayLink (30-120 Hz,
   CADisableMinimumFrameDurationOnPhone), Metal on the view's layer via
   `Surface.fromLayer`, CPU rasterizer as layer contents on failure;
   touches (single touch: down/move/up), safe area from safeAreaInsets
   (core lays the root inside it), keyboard: becomeFirstResponder while
   an editable element is focused, UIKeyInput insertText/deleteBackward,
   the keyboard's height from UIKeyboardWillChangeFrameNotification into
   `Device.keyboard`; scene background -> suspend (display link paused),
   foreground -> resume, applicationDidReceiveMemoryWarning -> trim.
   `DOVY_UI_TRACE=1` traces it. `bundle.sh [project] [target]` builds and
   makes the .app (Info.plist with the scene manifest, ad-hoc codesign;
   CODESIGN_IDENTITY for devices, no provisioning yet). `sim-check.sh`
   runs `ui/examples/hello-ios` in the Simulator with DOVY_UI_TEST=1 and
   the Metal validation layer: Metal's frame vs the reference (153 px
   differ, at most 1 level, 1206x2622 at 3x), a tap reaching the button,
   the keyboard up for the field and text typed through UIKit's
   insertText: reaching it, then Settings launched and the app relaunched
   (1 suspend, resumed). The tap goes through `AppWindow.tap`, the path
   touchesBegan: takes after reading the UITouch: a script cannot make a
   real UITouch. Not tested: memory warnings (no simctl command; the
   Simulator's menu item works by hand), a real device.
   Text input (21 Dec, `textinput.dovy`): DovyView adopts UITextInput.
   UIKit sees the focused field as a document of UTF-16 units, the
   field's text with the composition (marked text) at the caret;
   `TextModel` converts to the field's character indices (a character
   beyond the BMP is two units). setMarkedText:selectedRange: sends
   `InputEvent.Compose`, unmarkText and replaceRange:withText: send
   `TextInput`; positions and ranges are DovyTextPosition/DovyTextRange
   (UITextPosition/UITextRange subclasses made at run time, offsets in
   class_addIvar ivars, autoreleased); caretRectForPosition: and
   firstRectForRange: use the new core `Handle.caretRect(index)`; the
   tokenizer is UITextInputStringTokenizer; a change UIKit did not make
   (a tap moving the caret) is told to its inputDelegate each beat.
   VoiceOver (21 Dec, `accessibility.dovy`): the view is an accessibility
   container (isAccessibilityElement NO, accessibilityElements) whose
   elements are DovyAccessibilityElement objects, one per handle key, made
   from the same Handle tree, roles, labels, text, checked state, values
   and bounds the AT-SPI bridge reads (`readable` and `spokenWith`, unit
   tested on macOS); accessibilityActivate clicks (or focuses a field),
   increment/decrement press the arrows on a slider; the array is rebuilt
   only when `paintCount` moved, and a change of its shape posts
   UIAccessibilityLayoutChangedNotification. The macOS shell's
   bridge is ui/shell-macos/src/accessibility.dovy.
   Gestures (21 Dec): core has `InputEvent.Pinch/Pan/LongPress`,
   `GesturePhase` and `Modifier.onPinch/onPan/onLongPress`
   (`ui/core/src/gestures.dovy`, tests in `gestures_test.dovy`): a pinch
   or pan goes to the element where it began until it ends; a long press
   runs the element's own or opens the context menu, and the release
   clicks nothing. The iOS shell puts UIKit's pinch, pan and long-press
   recognisers on the view (recognising together, cancelsTouchesInView
   NO), multipleTouchEnabled YES, and the pointer follows the first
   finger only. sim-check also checks composition (marked text shown,
   committed), a dictation-style replaceRange, the caret rectangle, the
   elements VoiceOver reads and a double tap through them, and the three
   recognisers with their actions called by a stand-in recogniser
   (DovyFakeGesture: a script cannot put two fingers on the Simulator).
   Left: device signing and provisioning, rotation checked by a test,
   selectionRectsForRange (empty: no selection handles yet). The iOS runtimes
   vanish from the CLI when it is rebuilt without DOVY_RUNTIME_TARGETS.
   Next: layers, state/redraw counts
   in the inspector; the web row is at 75% (WEB TARGET above).

10. **5.2 Dovy-Cache** (cloud thread, 15-16 Dec; `cache/`). Done: one
   node (`cache/server` is the `dovy-cache` command, on package
   `dovycache` in `cache/core`). `Store` is one `shared class` (its lock
   is Redis's atomicity) holding a `Db` per SELECT index; each container
   (hash, list, set, zset, stream) is a `shared class` mutated in place,
   because `Map.update` copies values. `commands.dovy` holds 209 commands
   with Redis's arity, flags and key positions (generated once by a
   script; edit by hand now). Blocking commands: `Connection.waitFor`
   asks `Store.runOrWait`, which adds the client to a queue in ticket
   order under the store's lock; a write moves the queue to `woken`,
   served one client at a time (each signals the next), so clients are
   served in the order they blocked. A blocking command that found
   nothing touches no key (else two blocked clients wake each other
   forever). A watcher task reads the socket while a client waits, so a
   client that hangs up ends its wait. Scripts are Dovy functions given
   in `CacheOptions.scripts`, called with `FCALL`, undone on `Err`; `EVAL`
   is refused. Tests: `cd cache/core && dovy test` (with a path argument
   `dovy test` runs the default group instead). Redis 7.4.0's own suite
   in the cloud: clone redis at 7.4.0, `apt install tcl redis-tools`,
   start `dovy-cache --port 7379`, then `./runtest --host 127.0.0.1
   --port 7379 --single unit/type/list --tags "-needs:debug -needs:repl
   -needs:pfdebug -needs:save -needs:latency -needs:local-process"
   --no-latency --clients 1`. Strings, incr, zset and stream pass fully;
   list 246/248, set 113/115, hash 73/75; `unit/sort` needs `EVAL`;
   keyspace and stream-cgroups have a few gaps (entries-read shown as nil,
   COPY of a stream's node count, consumer active-time). The cluster
   (`cache/core/src/cluster.dovy`, tests in `cluster_test.dovy`): a
   metadata Raft group (1) on every node holds the layout as
   `MetaCommand`s; data groups (100 on) own slot ranges, each kept on
   `replicas` nodes, and each group's keys sit in a `Db` of their own on a
   node (`Spaces`), so a group's log only touches its own keys. Writes go
   through `CacheLink.write` to the group's leader; replicas apply with
   the same time and seed. A slot moves by EXPORTSLOTS (the old group
   freezes it), IMPORTSLOTS, meta `Move`, DROPSLOTS, `Settled`, each step
   idempotent and driven by the metadata leader. The metadata leader's
   `reconcile` makes live labelled nodes (`cacheLabels(id)`) voters, moves
   lost nodes' replicas, gives a new node a group (`AddGroup`) and spreads
   slots; every node hands groups it leads beyond its share to a replica
   (`RaftService.transferLeader`, added to std). `dovy-cache --node-id N
   --cluster HOST:PORT --seeds ... [--join]` runs a node; redis-cli -c and
   redis-py's `RedisCluster` kept every key through a join and a kill -9
   (replicas must be 3: a group of 2 stops when one is lost).
   Persistence: `--dir` / `CacheOptions.logs` keeps the groups' FileLogs;
   a restarting node opens the groups it has `group-N` dirs of (`Local`),
   applies metadata side effects only after it replayed to the META
   leader's commit (`settleLocal`); whole-cluster restart tested.
   `client.dovy`: `CacheClient` (shared class, follows MOVED, keeps
   connections; I/O outside its lock) and `cacheStore(client)`, the
   `cache.CacheStore` (a value of three shared functions, in std/cache)
   behind `@Cached(store = "name")` registered with `cache.useStore`.
   `cluster_test.dovy` writes `@cache.Cached` (not `import cache.{Cached}`):
   in the library view dovyc reports an annotation import used only in a
   test file as unused and the Rust compiler does not (selfhost warnings).
   Snapshots (16 Dec): every `snapshotEvery` entries (100,000,
   `--snapshot-every`) a data group's keys at the last entry's time go into
   `GroupSnapshot` via `service.compact`; the cache starts Raft with
   `RaftConfig.replaySnapshot = true`, so a restarted replica gets its
   snapshot first (others keep state on disk and leave it off). Pipelined
   writes to one group share one entry (`clusterGroup` in server.dovy;
   `applyEntry` answers an Array for several non-MULTI commands).
   Since (16 Dec, later): READONLY reads from replicas; seeded fault
   simulations (`sim_test.dovy`: `cluster.simulate` with torn-write disks,
   nodes run in-process with `CacheOptions.listen = false` and
   `CacheServer.execute`; a cut, a crash and a new node 4, then node 1
   restarted on its own disk); they found and fixed FileLog.open not
   syncing the parent of a new group dir, and a metadata leader never
   replacing a node it had never seen (`MemberLog.expect`). GEO*,
   BITFIELD(_RO), hash field TTLs (HEXPIRE family; `HashObj.ttl` + `at(now)`
   set by `Db.find`, lazy per field, `Db.expireFieldsSample` in the expiry
   cycle, DUMP kind 6). CLUSTER SLOTS/SHARDS list a replica only if it
   leads no group: redis-py keeps one role per node and took every leader
   but one for a replica (FLUSHALL hit one node). DBSIZE/KEYS/SCAN see led
   groups only (all kept ones after READONLY). redis-py 8.2.1 (clone the
   tag, venv, `pytest -m 'not onlynoncluster and not redismod and not
   fixed_client and not multidb_integration' --redis-url=redis://localhost:16379/0
   --redis-cluster-nodes 3`, ignoring test_scenario, test_asyncio,
   test_credentials.py, test_multidb, test_observability): 857 pass, the
   rest Lua 60, tracking 21, ACL 19, TLS 10, MONITOR 5, other 42.
   Then (16 Dec, later; 5.2 at 95%): `ACL` (`acl.dovy`, command table
   `acl_table.dovy` generated from Redis 7.4's command JSONs), `CLIENT
   TRACKING` (`Store` keeps the tracking table, `Outbox` holds
   invalidations per target, each connection's `Sink` orders them around
   replies), Lua scripts on a Lua 5.1 interpreter written in Dovy
   (`cache/lua`, package `dovylua`, with cjson/cmsgpack/bit/SHA1;
   `scripting.dovy`: interpreters are plain classes, so they cannot live in
   the shared `Store`: each connection has its own `LuaEngine`, passed into
   `Store.run/runBatch/exec/applyEntry`, and the store keeps only values,
   `ScriptState` with script bodies and library code, rebuilt per engine
   when its version changes; a cluster's EVALSHA goes into the log as EVAL
   with its body; eval/evalsha/fcall carry `may_replicate`), and TLS 1.3
   (`--tls-port`, `TlsStream.writeHalf()` added to std: a shared
   `TlsWriter` so other fibers write while the owner reads). redis-py with
   all test files but test_credentials.py (`ls tests/test_*.py`; the
   `tests` dir pulls test_multidb's conftest, which needs pybreaker), certs
   made with openssl in dockers/{standalone,cluster}/tls (CA with
   keyUsage, or Python 3.13 refuses it), pip cryptography+requests: 979
   pass on three nodes, 983 on one (958 and 956 before). Keyspace notifications (notify.dovy),
   MONITOR and CLIENT KILL filters/CLIENT LIST TYPE|ID done since; their
   redis-py tests pass. SCRIPT KILL too (ScriptWatch atomics read
   without the store lock; Interp.step sleeps 0 ms every 65536 steps so
   other fibers run, since the runtime does not preempt), SLOWLOG,
   COMMAND key specs (src/key_specs.dovy, generated from Redis 7.4's
   src/commands/*.json), GETKEYSANDFLAGS, ROLE.
   17 Dec (thread "Finish Dovy-Cache", 5.2 at 99%): `cache.invalidate(f)`
   (std/cache: `KeptCaches` by qualified name, `storeKey` puts the
   function's generation from the store in every key, `invalidate` writes a
   new generation into every registered store; new prelude parameter
   annotation `@FunctionName`, filled in check.rs `fill_function_name` and
   checker.dovy `fillFunctionNames`; dovyc's `target.qualifiedName` now has
   the package as Rust's; tests run/ and errors/cache_invalidate). ioredis
   5.11.1 (clone tag v5.11.1 to /tmp/ior, `npm install`, a dovy-cache on
   6379, `TS_NODE_TRANSPILE_ONLY=true NODE_ENV=test npx mocha
   --no-experimental-strip-types "test/helpers/*.ts" "test/unit/**/*.ts"
   "test/functional/**/*.ts"`): 620 pass, 0 fail; cluster suite
   (`test/cluster/**/*.ts`, three nodes on 3000-3002, cluster ports
   4000-4002): 14 of 17, the rest expect replica-only nodes 3003-3005.
   Fixed on the way: `waitFor` keeps reading a blocked client so a hangup
   after pipelined commands frees it without an answer; MONITOR shows
   commands that fail when run (`refusedBeforeRunning` in resp.dovy);
   PUBLISH crosses nodes (`PublishRelay`, a queue and fiber per peer, mesh
   entry `cache.publish`); SSUBSCRIBE/SPUBLISH route by slot; PUBLISH in
   MULTI on a cluster; `CLUSTER SETSLOT` (NODE moves the slot via
   MOVESLOTS and waits). Production: `--metrics-port` (prometheus.dovy,
   read at scrape time via `Store.infoQuietly`), `--appendfsync
   always|everysec|no` (std `RaftService.start(syncEvery)` + `SyncAll`,
   logs synced on stop), SIGTERM -> `CacheServer.shutdown()` ->
   `CacheLink.handOff` (leaders, metadata included, moved before close),
   `cache/tests/rolling_restart.py` (three processes, redis-py writer; give
   each node the OTHER nodes as `--seeds`: a node whose only seed is itself
   does not find the cluster again), cache/docs/operations.md.
   17 Dec, later: replica-only nodes (`--replica-only`; Raft learners:
   `MetaCommand.Readers` appended LAST to the enum so old nodes decode
   the others, `LearnersRequest` on mesh entry `cache.learners`,
   `placeReaders` in reconcile; `changeHere` now keeps the learners when
   it changes voters; label `dovy-cache-role=replica`, RaftPeer.learner).
   Readers keep no logs and join like `--join`. `--sentinel-master NAME`
   (CacheLink.sentinel/single: one group, no group per joining node,
   CROSSSLOT skipped, `SENTINEL` commands, `+switch-master` fiber, ROLE on
   cluster nodes). MIGRATE, WATCH answers MOVED, PUBSUB NUMSUB flat array,
   DEBUG ERROR, stream lag trusted only from the first entry on.
   `rolling_restart.py --old-bin`: v0.2.0's dovy-cache is built from tag
   v0.2.0 with the v0.2.0 `dovy` release binary (gh api asset download).
   "SCAN across nodes" in redis-py only needed replicas. Test runs:
   redis-py (six nodes: 3 + 3 `--replica-only` on 16379-16384, plus a
   single node on 6379 for ioredis's global hooks): 989 pass, 6 fail;
   Sentinel suite `--sentinels=localhost:26379,... --master-service
   redis-py-test` 53 pass. PSYNC (single node only): empty RDB, then
   the keyspace as commands (`Store.startFeed`), then each write
   (`feedWrite`: verbatim when `sameOnReplica`, else the key's state as
   MULTI/DEL/rebuild/PEXPIREAT/EXEC; evictions and expiry as DEL; HLL in
   Redis dense format via `redisDenseHll`). Acks subtract each replica's
   snapshot bytes (`feedSnapshots`). Trial: redis-server 7.0 with
   `--replicaof`, script kept as the server_test "a Redis replica
   attaches with PSYNC...". 5.2 is 100%. Left (not on the roadmap):
   partial resync, CLUSTER ADDSLOTS/DELSLOTS, faster writes (runtime
   wake-ups dominate).
   17 Dec, night (speed lane, user's priority): the Redis comparison is
   kept OFF dovy.cc and the cache docs at the user's request (raw numbers
   in bench/results/2026-12-17-cache-vs-redis-linux-x64.json and
   bench/cache/raw-2026-12-17; Redis 8.12.2 binaries come from the
   docker image redis:8.12.2, `docker cp` of /usr/local/bin). Done: idle
   carriers poll epoll before sleeping (fiber.rs spin, `deliver_to`),
   clock fast path without context frames (prelude), cheaper command
   path. Limits found: one store lock caps one node near 600k cmd/s;
   cluster writes cost ~150 us CPU each over 3 nodes (refcounting,
   allocation, Raft messages). perf: apt linux-tools-6.8.0-1003-gke.
   Benchmark (16 Dec): `bench/cache/run.sh` against Redis 8.12.2 built
   from source in /tmp (a Redis cluster needs
   `--cluster-bus-port-protected-mode no`); `bench/cache/chart.py` draws
   the inline SVG of site/ecosystem.html from the results JSON. Losses:
   one node 73-82% of Redis one command at a time, 20-44% pipelined
   (fiber wake/park cost); cluster reads 40%, writes 8% (CPU per write,
   mostly small TCP sends between nodes). The std under `std/` is built
   into the `dovy` binary: after editing it, `cargo build -p dovy_cli`
   before `dovy build`, or the old std is compiled. Raft proposals now
   share one append per `ready` (`Raft.unsent`) and RaftService sends
   batches with the one-way `Cluster.post`. Tried and dropped: sending
   leader and follower messages in one batch per node when nothing syncs
   (the nodes then kept messaging each other at rest, about 100% CPU each:
   a loop worth finding).

11. **5.4 Dovy-AI** (cloud thread, 15-16 Dec; `std/tensor`, `std/ml`,
   `std/learn`, `bench/ai`, `ai/docs`). Done this lane: the AI suite
   (`bench/ai`: MLP, CNN and transformer LM written with `ml` beside their
   PyTorch originals, `data.py` writing the same `.npy` data, `run.py`
   timing both and drawing `assets/bench/ai-*.svg`); packed matrix
   products in `tensor.dovy` (`gemmShared`/`gemmPacked`/`micro`: B packed
   once into panels of 2N columns, A into slivers of 6 rows stored 8
   apart, a 6x(2N) kernel in registers, KC 384, MC 48, row blocks on async
   tasks; skinny products, n < 16 or m < 12, keep the older `gemm`);
   `Target.cpuHas(name)` in both compilers (release builds only, from
   clang's macros for `--cpu`); f32 `exp`, `tanh`, GELU and `softmax`
   on vector polynomials; `std/learn` (scikit-learn's estimators, checked
   against scikit-learn 1.10 by `tests/conformance/run/learn_models.dovy`;
   `bench/ai/learn` compares fit times); the `sklearn` porting pair
   (skipped where Python has no sklearn). The cloud's PyTorch comes from
   PyPI (download.pytorch.org is blocked): `python3 -m venv /opt/torchenv
   && /opt/torchenv/bin/pip install torch numpy scikit-learn`. Release
   builds of the `ml_*` conformance programs take 5 to 10 minutes each
   in the 4-core container. `Conv2d` unfolds into `[c*k*k, positions]`
   rows (`unfoldRows`/`foldRows`, runs copied in lanes) and multiplies
   `weight @ columns`; trees keep each node's rows in order of every
   feature (`presorts`) or sort with `sortPairs`. Matrix products read
   strided operands in place (`gemmStrided`, `Strides`; full row-major A
   slivers go straight to `microRows`), and attention uses
   `scaledSoftmax`/`softmaxBackward`. The shared VM's speed swings up to
   2x during a session: compare an old and a new build side by side
   (alternating runs), never against numbers from earlier.
   17 Dec (thread "Advance Dovy-AI"): the `ml` training step in place
   (`Parameter.accumulate`/`zeroGrad` in the gradient buffers, Adam fused
   into `Tensor.adamApply` on Simd lanes, `scaledAddSquares`,
   `sumOfSquares`, `fill`); `List.__addUnset` (prelude `appendUnset`,
   lowered as reserve + len += n) so buffers written whole are not
   zero-filled; `Simd.sqrt` in both compilers (integer lanes too); MIR
   no longer pins inout lists around `+ N` (`SizeParam` is not a write),
   which removed atomic retain/release from `microRows`. A/B (alternate
   runs, /tmp/ab.sh style): LM step -14%, MLP -27%, CNN -5% (CNN is the
   skinny `gemm`, compute-bound). Autodiff in both modes: `if`
   statements assigning `var`s (`Part`, `branches`, `bodyRest` in
   diff.rs / diff.dovy), `let`s in branch arms, `break`/`continue` guards
   anywhere at the top level of a loop body (a stop flag carried through
   the loop); tests run/autodiff_statements, errors/autodiff_statements.
   perf works in the container (`apt-get install linux-tools-generic`,
   binary under /usr/lib/linux-tools/*/perf). Then: `dotProducts`
   (tensor.dovy) for long-k products whose rows of `a` and columns of
   `b` run along k (weight gradients `g @ x.t`, Linear forward), k in
   fixed groups of 4096 summed in order so results do not depend on the
   worker count; `gemmColumns` splits a packed product with fewer row
   slivers than workers by columns (each task packs its own panels):
   CNN step -31%, LM unchanged (splitting by columns whenever n >= m
   made LM 4% slower: not kept). Multi-node training:
   `ml.cluster.DataParallel` (std/ml/cluster/trainer.dovy, module
   `ml.cluster`, listed in stdlib.rs and driver/stdlib.dovy), trait
   `ml.Optimizer` (stateTensors/restoreState on SGD and Adam),
   `ml.checkedState`/`applyState`/`stateTensorsOf`; test
   run/ml_data_parallel (crash, restart, checkpoint, resume; same output
   from dovyc). A remote block cannot capture function values, and the
   types it captures or returns must be imported in its file (generated
   task text names them unqualified). 19 Dec (cloud lane "distributed
   ML"): both items done. All-reduce between workers: each worker keeps a
   `Replica` of the run (parameters, buffers, optimizer state at step v)
   in a per-node `RunStore` (std/ml/cluster/trainer.dovy); a share's
   gradients and buffers, weighted by rows, stay on its node; the caller
   then drives a reduce-scatter (`reduceSpan`: each node that ran a share
   sums one span of every share's vector in row order, fetching only the
   span node to node) and an all-gather (`applyStep`: each fetches every
   span and steps its replica to v+1 with an optimizer rebuilt from the
   new `Optimizer.recipe()` / `ml.OptimizerRecipe`, kinds sgd and adam;
   the caller's current rate is used, so schedules work). Remote blocks
   written inside std/ml/cluster work (no new task in `cluster`). New
   nodes fetch the replica from a holder (`Job.peers`), or from `Job.seed`
   on the first step and after `resume`; a node lost in the compute,
   reduce or apply phase makes the step run again without it (versions
   keep the previous replica until the next apply). `trainer.pull()`
   brings the caller's model/optimizer up to date (`save` pulls),
   `release()` drops the replicas, `holders`, `lastGathered` (0 with
   all-reduce), `allReduce = false` or an optimizer without a recipe keep
   the old gather on the caller. Buffers: `WorkerResult.buffers`,
   `shipBuffers`, `workerStep(buffers =)`; `gather` and the all-reduce
   average them by rows (running mean exact, running variance the shares'
   mean). Tests run/ml_data_parallel (extended), run/ml_data_parallel_buffers
   (BatchNorm, SGD momentum, rate change, all-reduce = gather path, buffers
   = one model's after a step), same in run, run --release, interpret and
   dovyc. The interpreter now answers `dovy_rt_worker_count` (1), so the
   ml/tensor programs no longer skip as "C functions". 19 Dec, second
   part: `ml.cluster.SyncBatchNorm2d` (std/ml/cluster/syncbn.dovy, listed
   in stdlib.rs and driver/stdlib.dovy; same names as BatchNorm2d): the
   shares of a step meet through a `SyncPoint` in the `syncKey` context
   that `runJob` sets, exchanging partial sums (count+sum, centered
   squares, then the backward sums scaled by the share's weight) node to
   node, keyed by step, attempt and exchange number. Shares with
   all-reduce now run in one round and any lost node reruns the whole
   step (`computeIndexed(once = true)`, `Job.nodes`, `Job.attempt`).
   `stepLoaded(batch, rows)` + `Rows` + `runJob(data = load)`: workers
   load their own rows. `onPhase` hook ("reduce"/"apply") lets tests crash
   nodes between phases. Test run/ml_data_parallel_sync (matches one
   model with BatchNorm2d per step and in parameters/running stats with
   SGD; with Adam a conv bias before BN drifts on float noise, its true
   gradient being zero; crashes before reduce and before apply). Third
   part (19 Dec): tensor and pipeline parallelism in
   std/ml/cluster/model_parallel.dovy (listed in both stdlib lists).
   `ColumnLinear`/`RowLinear` (Megatron; sliced from `Linear(seed)`'s
   init; sums through the same `exchange` with
   `SyncPoint(tensorParallel = true)`; each registers its parameters'
   split axis so `TensorParallel.state()` joins them), `runShard`.
   `PipelineParallel` + `runStage` (GPipe: one stage copy per
   micro-batch, activations/gradients as parcels node to node, gradients
   summed over micro-batches weighted by rows). Shared `Parts` runner:
   parts placed on live nodes, each stepped where it is with
   `OptimizerRecipe` (`ml.cluster.sgd`/`adam`), copied to the next node
   (`keepPart`); a failed part marks the attempt failed on every node
   (`markFailed`, `RunStore.whenParcel/whenPutOr` wake on it); the step
   reruns with lost parts on their backups. Tests run/ml_tensor_parallel,
   run/ml_pipeline_parallel (match a single model per step and in
   parameters; a node crash before a step makes the first attempt fail
   and the part move). Fourth part (20 Dec): `save`/`resume` on both
   (every part's values, optimizer state, split axes, step count;
   `Parts.seeds` give the state to the first step after resume, on any
   node count or replicas; test run/ml_model_parallel_checkpoint).
   `ShardedAttention` (heads split; Q/K/V rows, output columns; test
   run/ml_tensor_parallel_attention with SGD: the key bias has zero
   gradient and Adam amplifies its noise). `Schedule.OneFOneB` (default)
   and `GPipe`: stage i keeps min(n - i, micro) copies, micro-batch m on
   copy m % copies (`StageRun`). 2D/3D: `replicas` on both trainers
   (slot = group * parts + part; each part all-reduces its weighted
   gradients with the same part of the other groups through `exchange`
   with space "d{part}."; TP spaces "g{group}." / "g{group}s{stage}."),
   `PipelineParallel(shards =)` for tensor-parallel stages (part = stage
   * shards + shard; parcels keyed by receiving part). Tests
   run/ml_model_parallel_2d (2x2 TP and PP with lost nodes; 1F1B copies
   [3, 2, 1] vs GPipe [4, 4, 4]), run/ml_model_parallel_3d (2 pipelines x
   2 stages x 2 shards, a lost node). Fifth part (20 Dec): ZeRO in
   std/ml/cluster/zero.dovy (in both stdlib lists): `DataParallel(zero =
   1..3)`, pieces = reduce-scatter spans (`PieceAt(from, to, owner,
   backup)`, `trainer.layout`), owner steps its piece as one flat
   Parameter (elementwise SGD/Adam, so bitwise equal to stage 0; state
   names `K.0` per kind, globals `rate`/`steps`), copies it to the next
   reducer; phases shares -> reduce -> apply -> settle (settle drops old
   steps, below stage 3 joins the full vector as `full` for the next
   share; stage >= 2 drops shares/sums in apply). A lost node before
   every piece stepped reruns the step; after, the copy serves.
   `trainer.kept()` = elements per node (stage 0 now drops its old
   replica after stepping). Test run/ml_data_parallel_zero (4 nodes,
   Adam, SyncBatchNorm2d so a rerun on fewer nodes matches; kept per node
   1037/917/613/370; crash in apply and in settle; checkpoint of stage 3
   resumed at stage 2 bitwise). Sequence parallelism: `SequenceSplit`,
   `SequenceGather`, `SequenceShared(layer)`, `sequence = true` on
   ColumnLinear/RowLinear/ShardedAttention; `exchange` refactored into
   `collect` + `gatherAll` (all-gather) + `scatterSum` (reduce-scatter,
   only the slice crosses: `syncSlice`); the split shape is kept in
   `SyncPoint.sequence`. Test run/ml_sequence_parallel (MLP with LayerNorm
   Adam on 2/3 shards, attention block SGD on 3 and on 2 with a lost
   node). Interleaved 1F1B: `PipelineParallel(chunks = v)` (devices =
   stages / v, node d holds stages d, d + devices, ...), `chunkWork` runs
   `pipelineOrder` (Megatron order; needs micro % devices == 0), copies
   per chunk = most in flight, parcels kinds `act.c{chunk}` /
   `grad.c{chunk}`, `Replica.chunks` gives each parameter's chunk (saved
   as `part.k.chunks`); `pipelineTicks`/`timeline()` simulate the
   schedule (2 nodes, 4 micro: 1F1B idle 2 stages, interleaved idle 2
   half-stages). Test run/ml_pipeline_interleaved (vs whole model, lost
   node, checkpoint, 2 pipelines). Interleaving with `shards` is refused.
   Roadmap percentages unchanged: the Dovy-AI `ml` row's 2% left is
   autodiff (27.8, the ml-gaps lane), and the 29.10 row lists nothing
   left for training. Left: data-parallel timing on a real multi-machine
   cluster and GPU collectives (hardware); ZeRO pieces gathered layer by
   layer rather than whole (stage 3 fetches the whole model per share);
   ring/context parallelism for attention over very long sequences;
   interleaving combined with tensor-parallel stages. AI benchmark (17 Dec, bench/results/2026-12-17-ai-cpu):
   bench/ai/jax (JAX 0.12 + optax ports), inference timing in all three
   (`inference` in torch/common.py and jax/common.py, a function in each
   .dovy), charts ai-first-step/ai-infer-one/ai-infer-batch; torch, jax,
   optax install from PyPI into /opt/torchenv. Dovy wins memory (3-28x
   less than PyTorch) and first step vs JAX; loses training speed (PyTorch
   3-4x faster) and batch inference (4-8x). Evening: unsafe
   `getUnchecked`/`Simd.loadUnchecked` (both compilers) in microRows,
   micro and dot kernels (packed kernel 51 -> 82 GMAC/s), `Simd.bits`
   (exp without table/convert), `matmulAdd` (bias in the product),
   `Layer.backwardParameters`, gathers for transposed packB, TASK_WORK
   (4M MACs per task): steps 5.0->3.4, 16.7->14.5, 48->36 ms; PyTorch 4
   threads now 0.29-0.49x. Then (17 Dec night) why four cores were no
   faster than one: a new task waited 200 µs on its creator's carrier
   before another could steal it, and sleeping carriers took longer to
   wake than a product's work. fiber.rs now lets an idle carrier take a
   fresh task at once (`ready` wakes one, `steal` checks
   `has_new_task`) and keeps carriers spinning for `BURST_NANOS` (1 ms)
   after a task starts (`NEW_TASKS`, `BURST_UNTIL`; spec 11.1). Batched
   products are shared out by whole products (`stacksShared`,
   `stackProducts`), exp/tanh/gelu/gelu' of large tensors in parts
   (`lanesShared`), and parts are joined with the new
   `List.__setRun(at, from, start, n)` (one memcpy; intrinsic
   `copyRunRaw` in list.rs and lists.dovy; run/list_set_run). A/B: LM
   35 -> 27.6 ms, MLP 3.35 -> 2.59, CNN 14.1 -> 12.8, same losses.
   GOTCHA: passing `Tensor<T>` into a new generic helper widened the
   effect checker's type-parameter sets so that `ContextKey.get` "may
   park" through a lambda (9 autodiff programs failed to build with a
   lock error): pass the lists, starts and steps instead. Fused Q/K/V
   projections gave nothing measurable (dropped). Next for speed: writes
   in place from tasks (they still build parts), single-thread kernel
   efficiency (PyTorch on one thread is still ~1.6x faster on LM),
   LayerNorm/softmax in parts. Benchmark rerun 17 Dec 23:00Z
   (bench/results/2026-12-17-ai-cpu-linux-x64.*, overwritten): Dovy step
   2.52/12.16/27.14 ms vs PyTorch 4 threads 1.76/5.05/9.93 and JAX
   2.12/7.99/13.53 (MLP/CNN/LM); assets/bench/ai-*.svg redrawn; bench/README.md AI text and the
   PNGs in project files ai-benchmark/ still show the earlier numbers.
   PAUSED 17 Dec 22:55Z at the user's request (all lanes but the
   Cartocrypt video). Next when resumed: refresh bench/README + charts,
   then the all-reduce of gradients between DataParallel workers
   (done 19 Dec, see above). Then: LayerNorm backward temporaries, loops/`var`s inside
   branches of @Differentiable code, MLIR and fusion, the `gpu` package
   with CUDA and Metal, genta.

12. **ORM, spec 24.6** (cloud threads, 16-17 Dec; `std/sql`, `crates/dovy_hir/src/repo.rs` and
   `mapper.rs` with their mirrors `compiler/src/hir/repos.dovy` and `mappers.dovy`, which change
   together). Done: see the 24.6 status in spec/24-conveniences.md (`@Version`, audit stamps,
   `@SoftDelete`, `@TenantId`, hooks, bulk writes, aggregates and `groupBy`, `scroll`, `@Filter`,
   converters, `@Encrypted`, `@History`, `@CachedRows`, read replicas, `@Mapper`, `@NaturalId`).
   17 Dec: events published inside a transaction wait for its commit, dropped on rollback
   (`events.Held`, `holding`, `deliverHeld`, `dropHeld`; `sql.Database.transaction` holds them;
   `publishNow` opts out; `run/transactional_events.dovy`). Composite keys (`@Id @Embedded`,
   `run/orm_composite_key.dovy`; the in-memory driver reads `primary key (a, b)`) and
   `@Retry(on = ["Conflict"])` through the new `Error.kindName` (`run/retry_on.dovy`,
   `run/transactional_retry.dovy`), both compilers. Test fakes (spec 19.7): the prelude's
   `test` (`TestKit`, per test through the `__testFakes` context key that both runners set
   with `__withTestFakes`): `test.clock`, `test.realClock()`, `test.env` (`TestEnv`, read by
   `__envVar` in os/config/term/zone and `__childEnv` in os.run/start), `test.random(seed)`
   (seeds `math.Random()` and UUIDs; `crypto.random` only with `crypto = true`); `sql` adds
   `test.database()` and `test.conflict(db)` (`build.rs` `dovy_test_gives_each_test_its_fakes`).
   New `math.Random` (xoshiro256**, `run/math_random.dovy`; runtime op 56 = entropy).
   Then `test.network` (only loopback by default), `test.http` (rules answered in
   `http.send`/`Client`/h3, `fakedResponse`), `test.disk` in `fs` (SimDisk set with the new
   `ContextKey.setForTest`). Left for 19.7: `select` deadlines under `test.clock`. 31 Dec: test doubles (19.7) in the Rust
   compiler: `crates/dovy_hir/src/doubles.rs` (a pass of the test view that rewrites `mock<T>()`,
   `stub(...)` and member-naming calls to same-length names and appends generated source; `redirect`
   swaps a doubled method for a dispatcher and keeps the body as `__real_<name>`), the prelude's
   `doubles.dovy`, `spy` in `check.rs`, `where =` as a named argument in the parser, and
   `std/http/stub.dovy` (`http.StubServer`); tests `build.rs` `dovy_test_makes_mocks_spies_and_stubs`
   over `tests/doubles/`. Left: the same pass in the Dovy-written compiler (`compiler/src` only lists
   the new prelude and std files), and the "Not yet" list of the status paragraph of 19.7. Relations to and from composite-key rows (`by` names an `@Embedded` field;
   `run/orm_composite_relations.dovy`; owned/@ManyToMany still refused). `@Filter` conditions checked against the migrations; `@On(phase = Phase.X)`
   (`run/events_phases.dovy`). Mappers are components of `wire` (`run/mappers_wire.dovy`). Left for the ORM: `groupBy` keys typed as `K`
   (tried 17 Dec: blocked on `fromValue<K>` inside a generic type's method, "expanded for each
   type", and on inferring K from a typed-query lambda: the lambda gets no hint while K is
   unknown).

13. **Go interop** (cloud thread, 17 Dec; spec 15.11). Done, in both
   compilers: `import go "path"` for Go's standard library and for
   modules of `[go-dependencies]`, `dovy add --go` / `remove --go`,
   `[go] version`, `dovy-go.sum`, and Go calling Dovy through `[lib] go`
   (a Go package beside a C library). The bridge generator is one Go
   program, `compiler/src/driver/gobridge.go`, embedded by both
   compilers (`crates/dovy_cli/src/gobridge.rs`, `include_str!`;
   `compiler/src/driver/gobridge.dovy`, `embed()`); a change to it must
   bump `generatorVersion`, which invalidates the stamp in
   `target/<profile>/go/stamp`. It reads APIs with `go list -export` and
   the gc importer, and writes `bind_N.go`, `dovyrt.go` and one
   `__go_<path>.dovy` per package; the std side is `std/golang`. Calling
   convention: bridge functions return 0 ok, 1 Go error (slots: message,
   type, error handle), 2 panic (text, stack); results in 8-byte slots.
   Dovy's SIGSEGV/SIGBUS handler (`dovy_runtime/src/sys.rs`) now chains
   to the previous handler for faults that are not stack overflows, so
   Go turns nil dereferences into panics. Tests: `selfhost_go` (skips
   without `go`; the cloud container has Go 1.24.7) and the tutorial
   `tutorials/15-calling-go.md` (skipped by `tutorials.rs` without Go or
   on MSVC). 19 Dec (generator `dovy-gobridge 2`): Dovy lambdas as Go
   `func` parameters (`shared (A) -> R`, `Result<R, golang.GoError>` for a
   trailing `error`): `std/golang` keeps them in a `Callbacks` registry
   under a number; Go calls `dispatch` through a C function pointer set
   by `dovygo_set_dispatch` (C side in the generated `dovycb.go`), a
   Dovy failure comes back as a Go panic `Dovy failure: ...`, and a Go
   finalizer lists the number as dead for the next `register` to forget.
   Directional channels are `Channel<T>` (elements: scalars, String,
   Bytes, `struct{}` as Unit): goroutines in `dovyrt.go` (`dovyPumpIn`,
   `dovyPumpOut`) move values through registered channel ends (op 0
   send/receive, op 2 the goroutine ended); the runtime counts them
   (`dovy_rt_external`, fiber.rs `EXTERNAL`) so a fiber waiting on such
   a channel is not reported as a deadlock. `Channel` got `pub let
   capacity` (prelude) for the Go channel's buffer. `[]byte` parameters
   are `inout Bytes` (Go works on a copy, copied back after the call,
   also on error). `--offline` sets `GOPROXY=off` (both compilers;
   `BuildUnit.offline` in dovyc). Tests: `selfhost_go`
   `both_compilers_pass_closures_channels_and_buffers`,
   `both_compilers_build_go_offline`; tutorial section "Functions,
   channels and buffers". Caveat found: the main fiber cannot be stolen
   (it runs on its thread's own stack), so while `main` is inside a Go
   call that waits on a Dovy channel, a producer fiber that `main` made
   ready on the same carrier waits; spec 15.11 says to feed the channel
   from an `async` and call Go from `main`. Checksums are `[[foreign]]`
   kind `go` entries in `dovy.lock` (`sha256` = module h1, `gomod` = go.mod
   h1; a legacy `dovy-go.sum` is read once and removed), and `dovy vendor`
   runs `go mod vendor -o vendor/go` in the bridge; a build with
   `vendor/go/modules.txt` copies it into the bridge and uses
   `-mod=vendor` (test `both_compilers_vendor_go_modules`, skipped when
   proxy.golang.org is unreachable). 20 Dec (generator `dovy-gobridge 3`):
   func parameters are nullable (`null` is `nil`); Go funcs returned are
   `shared` Dovy closures over a `GoValue` calling a generated
   `goInvokeN(handle, args)` (one per func type, `fn.field == "invoke"`);
   `GoValue` and the binding classes are `shared class`es without `var`
   (no lock; `dovygo_release` ignores a second release), so handles cross
   fibers and channels; channels of handles are `Channel<Cls>` (elements
   never null); a source analysis (section "uses" of gobridge.go: parses
   the Go files of the package and of every package it calls, chaotic
   iteration to a least fixpoint, names matched as written, unknown uses
   count as all) decides whether a `[]byte` parameter may be written
   (else plain `Bytes`: `bytes.NewReader(data)`, `bytes.Equal`) and
   whether a bidirectional `chan T` parameter or returned local is only
   sent on or only received from (else it stays a handle); `[go]
   instantiate = ["slices.Max[[]int]", "path.F[T] as Name"]` in the root
   manifest binds instances of generic functions and types (`-inst` args
   to the generator; type arguments resolved by `typeOf`, missing ones
   inferred by `infer` from constraint core types; instance classes
   registered in `instClass` so other signatures use them). Tests:
   `selfhost_go` 9 tests (`both_compilers_bind_go_generics` new; the
   callbacks test covers nil funcs, returned funcs, handle channels,
   bidirectional channels, read-only bytes). 20 Dec (`dovy-gobridge 4`):
   func types with lists, maps and a variadic parameter (Dovy results
   written by `dovyPut`/`elemPutAt`, taken by `dovyTakeList`,
   `dovyTakeStrings`, `dovyTakeMap`); cross builds tested by `cross.rs`
   `go_programs_build_for_other_targets` (needs a dovy built with
   `DOVY_RUNTIME_TARGETS`, as CI does; here: `apt install qemu-user
   libc6-dev-arm64-cross mingw-w64 musl-tools`, `rustup target add` the
   three triples, build into a separate `CARGO_TARGET_DIR`): linux-arm64
   runs under qemu, windows-x64-gnu builds and links (Wine crashes in the
   cloud container, so it is not run there). musl targets refuse `import
   go`: Go's c-archive initializer reads argc/argv, which musl does not
   pass to `.init_array` functions (crash in `runtime.sysargs`). MSVC
   stays refused; spec 15.11 says why and the way through (a Go
   `c-shared` DLL built with MinGW plus an import library), not done
   because nothing here can build or test it. Left: MSVC, musl, func
   types taking or returning funcs, generics without `[go] instantiate`,
   macOS targets (need Apple's SDK, untested); dependency projects' Go
   modules are found by walking up to the nearest `dovy.toml`. Full
   conformance on main 28c4f81 (20 Dec, cloud container, 4 cores): dev
   (`programs_run_as_specified`, 493 programs, each also on one carrier)
   passed in 4 shards of ~32 min each (`DOVY_CONFORMANCE_SHARD=i/4`, in a
   `git worktree` with its own `CARGO_TARGET_DIR` so rebuilding `dovy`
   elsewhere does not swap the binary under it); errors and sections
   passed. Release and mixed were stopped: a release build takes 2-16 min
   per program here, so each mode would need 10+ hours even sharded; they
   are left to main's CI.
14. **Dovy-DB: who may copy a table** (cloud thread, 17 Dec; owner's ask:
   the owner of a table decides who gets a copy, each consumer where it
   goes). Done, in both compilers: `@Published(..., to = ["billing"])`,
   each name listed in the owner's `config/app.toml` as
   `[subscribers.billing]` (checked at build time, also for dependency
   types whose `<type>Publication()` the project calls), SQL `create or
   replace publication ... to ...`, `grant/revoke ... [version n]`,
   grants per version served only to an authenticated role (a server
   without users serves only `public`), re-checked before each batch and
   once a second idle, so a revoked database is cut off (42501) and its
   slot dropped. `dovy doc --data [--with PATH]...` writes a zoomable
   HTML map (template `std/doc/datamap.html`, model from
   `data_model` in replicated.rs and `dataModel` in replicated.dovy,
   byte-identical). Guide: `db/docs/sharing-tables-between-services.md`;
   runnable: `db/examples/microservices/run.sh` (3 processes). Tests:
   `db/replicate` (`dovy test` there; `pubsub_test` has the grant,
   refusal, revocation and no-auth cases), conformance
   `replicated_types` (run and errors), `doc_openapi.rs`. Left: a view of
   refused and active subscribers per role on the owner (today: logs and
   `pg_replication_slots`), dropping a revoked role's slot when it never
   reconnects (today: retention limits), slot commands open to any
   client on a server without users, TLS client certificates as identity.
15. **Finish 5.1 Dovy-DB and 5.3 Dovy-Stream** (cloud thread, 17-18 Dec,
   branch `claude/project-thread-e2os9q`). DONE: both at 100% on main
   (roadmap, README, dovy.cc). 17 Dec: live top-n and live queries over a
   cluster, fencing in `sql`/`events` (55F01), chunked Raft snapshots,
   measured clock drift, replicated state (follower reads, moving
   replicas, effects, behaviour versions), rolling upgrade 0.2.0 -> main
   -> 0.2.0 (`db/stress/rolling_upgrade.py`). 18 Dec: the memory growth
   under chaos was mostly the runtime's small-block pool: a worker that
   freed more than it allocated kept the blocks while other workers took
   new pages. `pool::spill` (crates/dovy_runtime/src/pool.rs) now keeps
   256 KiB per class and pushes the rest to the shared lists, when idle and
   every 4,096 frees or switches, at most every 2 ms (19 Dec: backing off
   to 256 ms while it moves nothing; each look walks 256 KiB per class and
   cost a Dovy-Stream node 40% of its CPU, see lane 8); spec 10.4 status,
   run/memory_freed_elsewhere; binary-trees +0.2% instructions. Soak:
   `chaos --rounds 1500 --seed 11` PASS in 74 min, 147,151 transactions,
   728 MB small-block pages at the end, levelling off after the first hour
   (results in db/docs/testing.md). Weekly CI `.github/workflows/db-sweeps.yml`
   (chaos seeds + `DOVYDB_SIM_SEEDS`). Stream's producer throughput vs
   Kafka moved to Phase 7's performance row; the charts come back to
   dovy.cc only once Dovy is faster. Ideas left: the cluster still holds
   ~700 MB of pages for six in-process nodes after an hour (transaction
   records kept an hour, memtables, block caches); measuring live bytes
   per node would say which to shrink. Listing live blocks mid-run: make
   `pool::stats` call `leaks::report()` temporarily, run with
   `DOVY_CHECK_LEAKS=list`.

16. **Scripting and shared hosting** (cloud thread "Build Dovy scripting and
   shared hosting", 18 Dec, branch `claude/project-thread-t8946t`). Done and
   on main: `std/script` (stage 1 of spec 31.10: a tree-walking interpreter
   written in Dovy, embeddable in any program: `ScriptHost`, `ScriptApi`,
   checks at load, sandbox, limits, `watch`/`refresh`), tests
   `run/script_language` and `run/script_host`; `hosting/serve`
   (`dovy-serve`, 31.11: `.dovy` pages over HTTP, FastCGI, CGI; `dovy test`
   in hosting/serve), `dovy serve` in both compilers, `dovy-serve` in the
   musl release archives; docs/26, tutorial 16; Phase 7 rows "Scripts" 35%
   and "Shared hosting" 85%. Tested under a real Apache (CGI with the
   `.htaccess` of tutorial 16, about 7 ms a request) and nginx (FastCGI).
   Stage 2, first part (19 Dec, branch `claude/adoring-goldberg-txspws`):
   DONE and on main: the full engine. `std/script/full.dovy` (`Engine.Full`,
   `Engine.Auto` the default, `Engine.Compact`; `ScriptHost(engine, dovy)`,
   `script.engine`) talks JSON lines to `dovy script-worker`
   (crates/dovy_cli/src/script_worker.rs), which checks the script with the
   Rust front end (whole language, `dovy check` messages, the script's own
   line numbers: API imports are blanked and the generated API, host-call
   stubs and `__dovyCall` dispatcher are appended) and runs it in the
   reference MIR interpreter (crates/dovy_interp: `Options.script` =
   `ScriptRun` with the host-call marker, deadline, depth, output and a
   named entry). Auto goes to the full engine only when stage 1 refuses
   ("not available in scripts"/"expected") and every API field and param
   is typed, so stage-1 outputs are unchanged. Test
   `tests/conformance/run/script_full` (passes dev, release, mixed; the
   conformance and tutorials runners set `DOVY_SCRIPT_WORKER`); docs/26
   section "The whole language", tutorial 16 section "Rules that use the
   whole language"; speed harness committed as `bench/script` (README has
   the 19 Dec table: stage 1 1.9x/3.1x/11.5x/3.0x/3.7x CPython 3.13 on
   loop/while/calls/lists/maps, the full engine 4.5x/3.9x/23x/10.6x/144x,
   load 140 ms). Roadmap: Scripts 40% -> 52%, Phase 7 20% -> 21%, overall
   83.2 -> 83.3 units; site/index.html not touched: on the next deploy the
   Phase 7 figure on dovy.cc can go to 21% and 7.1's step "The whole
   language in scripts through the compiler's front end" can say "Partly
   (worker)". `dovyc` has no `script-worker` (as it has no `interpret`):
   the worker is the Rust `dovy`.
   Stage 2, second part (19-20 Dec, same branch): DONE and on main.
   `@ScriptApi` traits: both compilers write `<name>ScriptApi<T: Trait>(impl)`
   (crates/dovy_hir/src/scriptapi.rs, compiler/src/hir/scriptapi.dovy,
   hooked into `with_generated`/`withGeneratedFor`; annotation declared in
   prelude.dovy; text checked identical between the two by dumping it);
   host functions use `script.argument<T>` and `ScriptApi.encode` (JSON
   through std json). The implementation must be a `shared class` (`any
   Trait` is not shareable). Network grants: std/script/net.dovy,
   `Allow(connect)` + `ScriptHost(fetcher = Fetcher(f))` serve a built-in
   `http` API (get/post/send) in both engines; refusals stop the script.
   Memory and task limits in the full engine: dovy_interp counts heap bytes
   (`ScriptRun.memory`, +4 MB for the wrapper) and live fibers
   (`ScriptRun.tasks`). Enums with fields and tuples: std json now writes
   `{"Variant":{fields}}` and tuples as arrays and reads both (`T.construct`
   on tuples allowed in both checkers); `enumType` takes `"Circle(r: f64)"`;
   tuples reach the host as lists. Also fixed: script_host.dovy's 200 ms
   limit under the reference interpreter (a patient host for the memory and
   counts checks). Tests: run/script_api, run/script_net, run/json_variants,
   script_full (memory/tasks cases). Roadmap: Scripts 52% -> 60% (Phase 7
   stays 21%); site/index.html not touched: on the next deploy 7.1's
   scripting figure can move up and its `@ScriptApi` / network steps say done.
   Stage 2, third part (20 Dec, same branch): DONE and on main.
   `Script.function<F>(name)` (std/script/typed.dovy: `TypedFunction` with
   call0..call4, signature from `F.name`); `@PluginInterface` traits: both
   compilers write `@ScriptAdapter class <Trait>FromScript(source)` (same
   scriptapi files, `script_generated`/`scriptGenerated`, text checked
   identical), `host.loadAs<I>`/`compileAs<I>` (`load<I>` can't be a
   type-overload). `.dovyi`: `ScriptApi.declarations()` is valid Dovy,
   `host.writeDovyi(dir, allow)` writes it plus script.toml; `dovy check
   DIR` with a script.toml checks every script through a quiet worker child
   (script_worker.rs `check_folder`; test crates/dovy_cli/tests/script_check.rs).
   Confinement: crates/dovy_cli/src/confine.rs (seccomp + Landlock ABI 1
   on Linux, `sandbox_init` profile on macOS, untested there; libc dep);
   diagnostics read from a stderr file instead of spawning `dovy check`;
   `DOVY_SCRIPT_UNCONFINED` for debugging; op `confinement` for the test.
   Disk cache: dovy_mir types derive serde, `Program::to_bytes/from_bytes`
   (postcard); `ScriptHost(diskCache = dir)` -> `dovy script-worker --cache
   DIR` (Landlock write grant); key = FNV-1a of build identity (version +
   exe size + mtime), name, source, api, apis, allow; 150 ms -> 5 ms.
   In-process interpreter (first piece of the real stage 2):
   crates/dovy_cli/src/script_fast.rs turns host-callable functions whose
   MIR is only Int/Bool locals, Bin/Neg on 64-bit signed ints (And/Or/Xor/
   comparisons on I8 too), Goto/Branch/Return/Trap and Func calls into a
   register code sent as `"fast"` in the compile reply; std/script/fast.dovy
   runs it in the host (flat code/meta lists, one `inout` register list for
   all frames; a struct copy or a local `let code = p.code` per call cost
   20-40% on calls, measured). `ScriptHost(inProcess = true)` default,
   `script.runsInProcess(name)`. Bench (bench/script, `fast` column):
   loop 1.0x, while 0.7x, calls 1.5x CPython 3.13. Tests run/script_typed,
   script_plugin, script_cache, script_fast (each call both ways). Traits as
   handles: blocked on the language (`any Trait` is not shareable; `shared
   trait` is "not compiled yet"), noted in spec 31.3. Roadmap: Scripts 60%
   -> 70% (Phase 7 figure not recomputed, stays 21%); site/index.html not
   touched.
   Left, in order: the in-process interpreter for the rest of the MIR
   (f64 first, then strings/lists/maps/records as runtime values, then host
   calls), so lists/maps stop going to the worker; then the Dovy-written
   front end in the host (load under 20 ms with no worker; the compiler in
   `compiler/` would have to be linkable as a package); traits as handles
   once `shared trait` exists, `@Adapts`, editor support for script
   folders, `dovy build --script`. Old list: stage 2 (compiler front end + MIR interpreter, `@ScriptApi`,
   tasks, network grants, `Isolation.Process`, disk cache, editor support)
   and the speed target (12-18 Dec: vm.dovy fuses local/Int ops, compare+jump,
   `x op= y`, methods on locals, compiles lambdas, fast calls; vs CPython
   3.13: for-range loop 1x, while 1.5x, calls 12x, list building 3x, maps 6x;
   bench harness: a tiny project importing script.{ScriptHost}, rebuild
   `dovy` with cargo first since std is embedded in the binary). Pilot live on dovy.cc's OVH hosting:
   `hosting/serve/demo` is uploaded to www/demo by
   `.github/workflows/pilot-serve.yml` (push to main touching hosting/serve or std/script), with the
   static dovy-serve as CGI (`Options -MultiViews` needed on OVH; on OVH
   a request costs PHP ~96 ms vs Dovy ~134 ms TTFB; a one-line shell CGI probe at demo/probe/cgi/sh.cgi costs the same ~127 ms, so the gap is OVH starting CGI processes; OVH has no mod_fcgid for uploaded programs, probed 18 Dec). Logs (`[log]`, `--access-log`), the
   playground (`[playground]`, dovy.cc/playground.html) and Run buttons on the
   site's Dovy blocks (common.js reads `site/run-snippets.json`; regenerate
   them with `dovy-serve --runnable site > site/run-snippets.json` (no
   worker: what the server runs alone, the list the pages use) and
   `DOVY_SCRIPT_WORKER=path/to/dovy dovy-serve --runnable site > site/run-snippets-full.json`
   (with the full engine) after the site's pages or the interpreter change;
   `--runnable-report` prints why each other block does not run, `--play
   FILE` runs one file. 26 Dec: the playground passes what the compact
   interpreter does not read to the full engine (`dovy script-worker`);
   102 of 686 site blocks run that way (11 alone), every block of tutorials
   1 to 8. The rest are fragments, declarations that print nothing, or need
   what a sandbox does not give (http, sql, gpu, ui, other languages,
   projects of several files). The pages use the full list only when
   `www/run-snippets-live.json` exists on the host: pilot-serve.yml puts it
   there after a full-engine run on the live site and removes it when that
   run fails, so `./deploy.sh` is safe at any time. The worker is
   `dovy-script-worker` (crates/dovy_worker: `dovy`'s script_worker.rs,
   script_fast.rs, confine.rs, diag.rs and stdlib.rs by `#[path]`, with a
   front end for one script; change `frontend` there when main.rs's
   check_and_lower changes what a script's check does), uploaded as
   `cgi-bin/dovy-script-worker` (denied to the web) only when it is
   under 20 MB: the host is OVH's free plan, 100 MB in all. pilot-serve.yml
   fails when a transfer or the live check fails, and uploads under a
   temporary name. OVH letter drafted,
   not sent: the owner sends it only once the demo is ready.
   PHP migration (owner, 18 Dec: "dovy script must support all php
   scripting features like session"): pages have file imports, uploads,
   typed sessions, flash, CSRF, password hashes, mail ([mail]), MySQL
   ([database] + `import db`, hosting/serve/src/database.dovy over
   db-drivers/mysql), and `text`/`time` got sprintf-style format, number
   format, patterns, hashes, date format/parse in zones
   (run/script_php_helpers). `dovy-serve --from-php PATH` (src/php.dovy)
   converts PHP pages; `.php` URLs run `.dovy`, PHP sources never served;
   guide docs/27-moving-from-php.md. To test the database part locally:
   `apt-get install mariadb-server`, start `mariadbd --user=root
   --datadir=/tmp/mdb/data --socket=/tmp/mdb/sock --pid-file=/tmp/mdb/pid`
   after `mariadb-install-db`, then `DOVY_SERVE_MYSQL_URL=mysql://...
   dovy test` in hosting/serve. Template pages (owner, 18 Dec: "why not
   ... a specific extension like dhtml"): `.dhtml` = HTML with `{{ }}`
   escaped, `{{{ }}}` raw, `{% if/for/end %}`, `{% include "_part.dhtml" %}`
   (src/template.dovy, turned into a page script, lines mapped back,
   kept in `.cache/templates/` for CGI); `--from-php` now writes
   `x.dhtml` pages and `_x.dhtml` parts for included HTML (`dovyToTemplate`
   over the converted script). The demo (hosting/serve/demo) is templates
   with dovy.cc's header and footer (`_header.dhtml`, `_footer.dhtml`;
   keep them in step with the site's nav). Left: classes/objects in pages
   and in the converter, an HTTP client behind a grant, sharing
   PHP sessions during a migration, a MySQL database on the OVH demo
   (the free plan has none; the owner must create one).

17. **Database schema versioning, spec 24.6** (cloud thread, 20 Dec;
   `db-drivers/migrate`, `crates/dovy_cli/src/db.rs`,
   `compiler/src/dbcmd.dovy`, `crates/dovy_hir/src/schema.rs`,
   `compiler/src/hir/schema.dovy`). Owner's decision (spec/decisions.md,
   2026-12-20): Flyway as the base, Hibernate-style generation only into
   reviewed files, Liquibase's rollback/preconditions/contexts without
   XML; the engine is the `migrate` package in `db-drivers`, not std;
   `dovy db` and `dovyc db` call it. Roadmap: Phase 7 row "Database schema
   versioning (24.6)", 7%. The full list (keep it marked as items land, in
   the roadmap row and spec 24.6's checklist too):
   1. history table with checksums (version, description, checksum,
      installed_on, execution_time, success; edits refused; gaps refused
      unless `outOfOrder`);
   2. lock against concurrent startup (PostgreSQL advisory lock, MySQL
      `GET_LOCK`, lock row for SQLite, Dovy-DB and others);
   3. CLI on real databases: migrate, status, validate, baseline, repair,
      undo with `--url` or the `config/` datasource; ledger by default;
   4. startup modes Validate, Migrate, Create, CreateDrop, None, with
      defaults per profile (dev Migrate, test CreateDrop, prod Validate);
   5. baseline and repair;
   6. rollback with `-- down` sections (`dovy db undo [n]`, written by diff);
   7. repeatable migrations `R_name.sql`;
   8. code migrations in Dovy (`fun up(db: Database): Result<Unit>`);
   9. dialect overrides and relation-key indexes;
   10. the `migrate` package with locks and dialects per driver, and
       `std/sql` forwarders (`db.apply`, `db.migrate`) for one release;
   11. every data model: SQL row and column tables, documents, key-value,
       vectors, geo, graphs, time series; each with diff from its annotated
       types, migration steps and startup validation.
   Order: SQL first (1 to 10), then the models in the order of 11.
   State (26 Dec): all of it done, 7.2 at 100%.
   Then, same session, the row "What Spring Boot has" (26 Dec, 100%): the
   packages `batch`, `outbox`, `flags`, `gateway`, `hypermedia` in
   `packages/`, and `[modules]` of `dovy.toml` (`module_refusal` in
   crates/dovy_hir/src/packages.rs, `moduleRefusal` in
   compiler/src/hir/packages.dovy). Tests: `cargo test -p dovy_cli --test
   build -- modules_import the_service_packages`. `batch`,
   `outbox`, `kv`, `vector`, `geo`, `graph` and `timeseries` run on real servers in `cargo test -p dovy_cli --test
   models_sql`, when `DOVY_POSTGRES_URL` and `DOVY_MYSQL_URL` name them
   (CI names none; SQLite always runs, and a `dovy-db` node was tried
   by giving its address as `DOVY_POSTGRES_URL`). The gateway streams, keeps connections
   (`http.Pool`, std/http/pool.dovy) and carries WebSockets
   (`http.tunnel`). Left: HTTP/2 to the services; two processes fighting
   over one batch run, tried only in one process; publishing the packages
   in the index.
   Paused by the owner on 27 December at 10:20, for the language upgrade.
   Open, nobody on it: `ConcurrentMap` as an open-addressed table with 16
   stripes (local branch `claude/concurrent-map-table`, not timed: reads
   within 1.3 times a plain `Map` is the target, not met so far); context
   switches under 50 ns; `mir(instance)`; in Dovy-DB, plain indexes on
   several columns and queries inside `from`; an index through `pgvector`
   for `packages/vector`; the repository traits of 24.6 over `kv`,
   `vector`, `graph` and `timeseries`.
   What is where: `db-drivers/migrate/src/` (files.dovy: step files,
   sections, checksum, dialect overrides; dialect.dovy: the `Dialect`
   trait, `Postgres`, `MySql`, `LockRow`; lib.dovy: `Migrator`;
   schema.dovy: `db.schema(mode)`, `Tables`, `SchemaConfig`;
   command.dovy: what `dovy db --url` runs). `dovy db ... --url` writes
   and builds `target/db/runner` (crates/dovy_cli/src/dbrunner.rs; the
   same text in compiler/src/dbcmd.dovy, `runnerFiles`). Drivers report
   `Driver.dialect()`. Tests: `DOVY_DRIVERS=migrate cargo test -p dovy_cli
   --test db_drivers` (checks/migrate_memory, migrate_sqlite; the
   `// with: sqlite` line adds a driver), `cargo test -p dovy_cli --test
   db_url` (SQLite always; `DOVY_POSTGRES_URL` and `DOVY_MYSQL_URL` for
   servers), `--test db`, and selfhost_unit
   `dovyc_manages_migrations_as_dovy_does`. PostgreSQL in a container:
   `apt` has postgresql-16; MariaDB: `apt-get update && apt-get install
   mariadb-server`, `mariadb-install-db --user=root --datadir=/tmp/mdb/data`,
   then `mariadbd --user=root --datadir=/tmp/mdb/data
   --socket=/tmp/mdb/sock --pid-file=/tmp/mdb/pid --port=3306`. Not run
   yet: a `dovydb://` URL against a Dovy-DB server. `db.apply` and
   `db.migrate` in std are deprecated but not forwarders (std cannot
   depend on a package); remove them after one release.
   11a, documents (decision of 2026-12-23): the `dovydb_migrate` package
   in `db/migrate` wraps an embedded Dovy-DB as a `sql.Driver`
   (driver.dovy: `EmbeddedDriver`, `EmbeddedDialect`) so the same
   `Migrator` runs on it; the `migrate` package refuses a Model step
   (`.dovydb`) without a `ModelRunner`. 11b to 11f, the other models
   (decision of 2026-12-26), in the same package: commands.dovy (the
   lines of a step, `Command`), step.dovy (`ModelStep.run`, `models(db)`
   for code migrations with `reshape` and `reembed`), models.dovy (the
   annotations, `Models`, check and diff), lib.dovy (`Embedded`:
   `schema`, `diff`, `writeDiff`, `versions`, `command`). What the engine
   gained for it: `db/keyspaces` (a package of its own), declared types in
   `db/graph`, retention and rollups in `db/timeseries` (`maintain`, which
   the program's scheduler calls), rebuilds in `db/vectors` and `db/geo`,
   `Catalog.redefine`. Test: `dovy test` in each of those and in
   db/migrate (13 tests; its build takes 3 to 8 minutes in a debug
   compiler). Left out, on purpose: diffing `gist` and `gin` indexes from
   the types, key spaces encrypted by themselves, and repositories of the
   kinds `kv`, `vector`, `graph` and `timeseries` (24.6), which are not
   part of this row.
18. **Language and library gaps for ML ports** (cloud thread, 19-20 Dec;
   branch `claude/beautiful-brown-g7kurz`). Gaps found while porting a
   Python ML code base, each landed on its own in both compilers with
   conformance programs in run, run --release, interpret and dovyc.
   Done: `erf` and exact GELU; differentiable `abs`, `select`, `min`/`max`/
   `clamp` and Huber loss; three `@Differentiable` frictions; Unicode `Char`
   properties and `\p{L}` classes; regex look-around and a `Regex` shared
   between fibers (decision: a shared regex is a `lazy let`, not a `const`,
   since compiling it is not a compile-time evaluation); collection
   conveniences; recursive enums; `ml` pullbacks (`layer.apply`) and `Tape`;
   `ml` layers (GRU, LSTM, masked/cross attention, Transformer encoder and
   decoder layers, Conv1d, ConvTranspose2d, PixelShuffle, GroupNorm, SiLU,
   initializers; `run/ml_layers_more`); `@Differentiable` functions of value
   types (flattened into leaf parameters before differentiation by
   `crates/dovy_hir/src/diff/values.rs` and `compiler/src/hir/diffvalues.dovy`,
   gradients packed back into the value; `run/autodiff_values`,
   `errors/autodiff_values`); the `image`, `audio` and `video` packages
   (spec 17.14; `run/image_codecs`, `run/audio_codecs`, `run/video_ffmpeg`;
   checked by hand against PIL, NumPy and ffmpeg 6, including real videos,
   which the suite cannot assume).
   Left (recommended order): `List<Tensor>` parameters of `@Differentiable`
   functions (deferred: it needs list pullbacks in both transforms);
   forward mode, `jacobian` and `valueAndStep` of functions of value types,
   and value types as results; progressive JPEG (refused with a message
   today) and JPEG writing. Decision: no `@Register("name")` annotation, since
   injection already gives a registry by name (`@Component @Named("relu")`
   classes, received as `Map<String, any Activation>` from `wire`; checked
   in both compilers); essentials points ports to it.
   Later the same day, from the port's list: `compress.zip` (G16; spec
   17.13 "Zip archives", `run/zip_archives`); the HTTP client follows
   `HTTPS_PROXY`/`HTTP_PROXY`/`ALL_PROXY`/`NO_PROXY` (G17; std/http/proxy.dovy,
   `run/http_proxy` with a proxy written in the test; checked through
   this container's own proxy). Left: `https://` and SOCKS proxies, Zip64
   and Zstandard when writing zips.
   G18, release builds of ML projects (a generated 40-module project
   importing `ml`, 446k MIR statements, 4 cores): `dovy build --release
   --timings` puts 99.4% in codegen. Per part (4 parts of ~23 MB IR,
   direct mode past 8 MB): O3 ~20 s, then the optimized IR compiled to an
   object twice, ~35 s and ~38 s, the first only to read DWARF back for
   the trace table. Fixed in both compilers: the table is assembled
   alone and joined to the first object with `cc -nostdlib -r` when every
   function it names is a global symbol of that object (ELF, native
   builds; otherwise the old path; `DOVY_TABLE_JOIN=0` turns it off):
   102 s -> 67 s with `dovy`, 108 s -> 66 s with `dovyc`, traces
   byte-identical. What is left, in order of gain: (1) the Rust driver
   has no object cache for release parts (dovyc keys each part by its
   IR), so every release build compiles all of std's `ml`/`tensor` code
   again; (2) each part carries ~23 MB of IR for a small program: the
   std code reached through `ml` is most of it, so a cached prebuilt
   release object of std (or parts split by package, so std parts hit
   the cache) would take most of the rest; (3) parts are capped at
   min(cores, 8), and O3 time grows faster than part size. Noted, not
   from this lane: `selfhost_lower` reports a location difference for
   `view_handle_type` that was there before this work.
   20 Dec, Dovy-AI roadmap (5.4) only, at the peer's request: the
   automatic-differentiation row is at 100%: `List<Tensor>` parameters
   (`run/autodiff_lists`); forward mode, `jacobian` and `valueAndStep`
   over value types (`run/autodiff_values_forward`); loops, `var`s, jumps
   (`break`/`continue` in nested `if`s) and mesh operations inside
   branches (a branch holding a loop or making held values runs as a loop
   of one turn or none; mesh temporaries start as a seed of their kind
   named in the `if`; `run/autodiff_branch_loops`,
   `run/autodiff_mesh_branches`, `errors/autodiff_statements`).
   `DOVY_DUMP_DIFF=1` makes the Rust compiler print the transformed text.
   Next: tensor `sin`/`cos`/`asinh`/`log1p` (G28), then the MLIR backend
   row in parts (mlir-18-tools from apt matches clang 18), then the
   PyTorch benchmark row. Release object cache and progressive JPEG are
   dropped for now.
   G28 done (`run/autodiff_trig`). MLIR row, part 1 (30%): `@Fused`
   functions (tensors of one shape and scalars, element by element) are
   read as a graph by `crates/dovy_hir/src/fused.rs` =
   `compiler/src/hir/fused.dovy`, which writes the `dovy.tensor` text and
   one `linalg.generic` per function and rewrites the body to call
   `@Foreign("dovy_fused_<name>_<fnv32>_kernel")` when `..._ready()` is 1,
   else a loop in Dovy (same bytes; the interpreter answers 0 to
   `_ready`). Bodies are replaced by `= __fK(...)` padded to their length
   so diagnostics keep their offsets. `crates/dovy_cli/src/fused.rs` =
   `compiler/src/driver/fused.dovy` runs mlir-opt, mlir-translate and
   clang (found through `DOVY_MLIR`, the toolchain or beside clang; a C
   stub answering 0 otherwise, when cross-compiling or with
   `DOVY_NO_MLIR`). LLVM 18's math-to-libm refuses the whole math
   dialect, so kernels call libm by `func.call` and use `llvm.intr.fabs`
   and `sqrt`. Measured: axpy-like bodies 4.4x faster than plain tensor
   ops, but `tanh` 6x slower (libm per element against Dovy's vector
   polynomials). Next parts: vector math in kernels, fusion without the
   annotation, the `dovy.kernel` dialect, linear algebra through MLIR.
   PyTorch benchmark: torch installs from PyPI into a venv
   (download.pytorch.org is refused by the proxy). With PyTorch's default
   initialization in the Dovy programs, the MLP and CNN reach PyTorch's
   accuracy; the transformer loaded with PyTorch's own initial weights
   gives PyTorch's losses to 6 digits for 20 steps and its final 0.873,
   and over seeds both span about 0.80 to 0.87 (PyTorch's seed 1 is a
   lucky draw).
   20-21 Dec, the port's priority gaps (peer order: G31, G20, G21, then the
   14.10 layer families, then the portable parts of 27.7). G31 done:
   autodiff of batched and broadcast `@` (`matmulAdjointLeft/Right` in
   `std/tensor`, `run/autodiff_batched_matmul`); exact GELU on vector lanes.
   G20 done (training-memory row 97%): `Conv2d` keeps its input, not the
   unfolded columns, and unfolds parts of the batch on every core within
   `unfoldLimit` (`run/ml_conv_chunks`); `bench/ai/memory` measures peak
   memory against PyTorch (conv net 889 MB vs 935; two transformer blocks
   392 MB vs 1058). G21 (matrix products on every core), first part done:
   NC blocking in `gemmRows` (KC 256, MC 96, NCP 32 panels), and tasks
   write their parts into the result through `__bufferHold` + `memcpy`
   (`owned`, `writeRun`, `startProduct`; decision of 21 Dec;
   `run/tensor_shared_parts`): 2048x512x2048 at 200 GMAC/s on 4 cores vs
   130 (PyTorch 238). Left for G21: one thread runs at ~50 GMAC/s against
   PyTorch's 86. The 6x32 kernel alone reaches ~80 on data in cache (C
   with the same loop: 90), so the loss is in feeding it. Second part
   done: `List.__prefetch(i)` in both compilers (`llvm.prefetch`;
   `run/list_prefetch`), and `gemmRows` fetches the next `c` tile: one
   thread 45 -> 56 GMAC/s. Still left: a power-of-two row stride of `c`,
   packing and edges (the C copy of the loop reaches 70). Also serial: `Tensor.accumulate`, LayerNorm and
   the copies in `Conv2d`'s parts (`writeRun` is private to `std/tensor`).
   Measure on a quiet machine only: the suites double every time.
   Tools: `bench/ai/memory/run.py`; one product: a scratch program timing
   `x @ w.t`, `g.t @ x`, `g @ w` at 2048x512x2048.
   14.10 families (Layer library row): 1 activations done
   (`std/ml/activations.dovy`, `run/ml_activations`: 27 layers against
   PyTorch outputs and gradients, PReLU's checkpoint name), 2 losses done
   (`std/ml/losses.dovy`, `run/ml_losses`: 34 cases; `Reduction`,
   `MultiLoss` for several inputs; `crossEntropy` gained `weight`,
   `ignoreIndex`, `labelSmoothing`). Each new std file is listed in
   `crates/dovy_cli/src/stdlib.rs` and `compiler/src/driver/stdlib.dovy`.
   Private top-level names clash across the files of a package: check
   `grep "fun NAME" std/ml` first. Expected values come from a scratch
   Python script over `/opt/torchenv` that writes the whole test file.
   3 optimizers and schedules done (`std/ml/optim.dovy`, `run/ml_optim`:
   AdamW to LBFGS, Lion, LAMB, each resuming from `stateTensors`; the
   `Schedule`s over a `Rated` optimizer, CyclicLR, OneCycleLR without
   momentum cycling, ReduceLROnPlateau). Left in the spec rows: LBFGS
   line search, parameter groups, fused update, 8-bit state, chained
   schedules (they need a shared starting rate, PyTorch's `initial_lr`).
   Updates loop over `f64` lists, copying each tensor once a step.
   Also fixed on the way: autodiff found `@Derivative` targets by bare
   name across all files (a program's `softplus` took `ml.softplus`'s).
   4 normalization done (`std/ml/norms.dovy`, `run/ml_norms`; weight and
   spectral normalization left). 5 convolution options done
   (`std/ml/convnd.dovy`: a general N-d loop in `f64`, used by `Conv3d`,
   the transposed ones and by `Conv1d/2d` only when an option is set;
   `run/ml_conv_options`). Left: per-dimension kernel tuples, and a fast
   path for groups and dilation.
   6 pooling and resizing done (`std/ml/pooling.dovy`: per-dimension
   window lists in `f64`; `MaxPool2d`/`AvgPool2d` keep their fast path and
   go to it only for the new options; `run/ml_pooling`). Left: fractional
   max pooling, `area`/`nearest-exact`, `antialias`.
   7 attention as one call done (`std/ml/sdpa.dovy`:
   `scaledDotProductAttention` on batched products, GQA, rotary, ALiBi,
   sliding windows, `KVCache`, `GroupedQueryAttention`;
   `run/ml_attention_fused`). Left: the fused kernel itself, block-sparse
   masks, `Transformer`/`TransformerEncoder`/`TransformerDecoder`, MoE.
   8 recurrent done (`std/ml/rnn.dovy`: one engine for every layer and
   direction of `RNN`, `GRU`, `LSTM`; a finished row keeps its state, so
   packed sequences need no sorting; `run/ml_recurrent`). Left: dropout
   between layers, `proj_size`.
   9 embeddings done (`std/ml/embeddings.dovy`: `EmbeddingBag`,
   `oneHot`, `RowGradient`, `SparseAdam`; `Embedding` gained `maxNorm`,
   `scaleGradByFreq`, `sparse`; `run/ml_embeddings`). Left: sparse
   gradients for SGD and Adagrad.
   10 model tools done (`std/ml/tools.dovy`; `Parameter.requiresGrad`;
   `run/ml_model_tools`). Left: `model.to(device)`, hooks that replace.
   11 quantization done (`std/ml/quant.dovy`; `run/ml_quantization`).
   Left: FP8 on FP8 units, reading GPTQ/AWQ files directly.
   12 ml.functional done (`std/ml/functions.dovy`; `run/ml_functional_more`).
   Left: weight-taking layer functions, 3-D grids, bicubic.
   27.7 portable parts done: `dev.has`, `dev.cuda`, `Device.planned`,
   `gpu.Op` dispatch (`std/gpu/ops.dovy`; `run/gpu_devices`). Then, in both
   compilers (`crates/dovy_hir/src/kernel.rs` = `compiler/src/hir/kernels.dovy`,
   check in `kernel::check_backends` = `backendOnly` of
   `compiler/src/check/finish.dovy`): `@Kernel(variantOf = "k", on = "Cuda",
   minCapability = "sm_90")` (no launcher; the base's launcher picks the
   most specific variant with `on.reaches(major, minor)`;
   `run/gpu_kernel_variants`; since 27 Dec a variant's code is in the
   build: `hir.kernels` maps each `__kernelPtx_name` to its kernel, which
   lowering then reaches, `embed` finds it by file and name, and a stub
   left with its placeholder is a build error; `Cpu` variants have no
   stubs; devices keep loaded code by `KernelCode.id`, the package and
   name the launcher writes, not the bare name; `tests/gpu/variants`, run
   on Metal, not yet on CUDA or Vulkan), `@Op` + `@OpImpl(of, on, minCapability)` +
   `@OpGrad(of)` declaring `nameOn(..., on)` and `nameOp()`
   (`run/gpu_ops`), `@BackendOnly(on)` with its call error
   (`errors/gpu_kernel_variants`, `errors/gpu_ops`). Arguments are
   strings; decision of 22 Dec. Roadmap row 35%. A planned device's
   refusal names the kernel it got. Next: the per-backend packages with
   their intrinsics marked `@BackendOnly`, vendor modules,
   `dovy test --device`; then the MLIR backend and `gpu` package rows.
   22 Dec merges: main's faster GRU/LSTM (input gates as one product) is
   `fastApply`, used when a layer is one-directional and has no lengths;
   the general engine (`runRecurrence`) does the rest. Main's
   `recurrent.rowsOf` made `losses.rowsOf` `rowCountOf`.
   The Avro branch was redone on 22 Dec: `claude/avro-record-encryption`
   with main merged and its files (avro, avro.typed, avro.registry,
   crypto.records) added to `compiler/src/driver/stdlib.dovy` (51bc4a0),
   merged into this branch (cab9b29), so it reaches main from here.
   Known failures on main itself, not this lane's: `selfhost_unit`
   `dovyc_lays_out_the_units_of_dovy` (`ui/shell-linux` `GpuFrames.draw`
   against `frame`, the UI lane's) and
   `dovyc_writes_the_bill_of_materials_as_dovy_does` (`--size-report`
   puts the program's own functions under "C library and startup").
   Release conformance takes over two hours on this machine: only dev
   conformance, errors and selfhost were run for the 22 Dec merges.
   Kernel math (22 Dec, `d1976b1`): `f32`/`f64` math methods inside
   `@Kernel`. CUDA: `crates/dovy_codegen_gpu/math/math.c` (fdlibm in plain
   arithmetic), compiled to `math.ll` by `math/generate.py` (rerun it after
   editing math.c; needs clang with NVPTX), included in a kernel's IR only
   for the functions it calls (`ptx::math_ir`, since `llc` keeps every
   function). Metal: `precise::` plus `dovy_expm1/log1p/cbrt/erf/erfc` in
   the MSL prelude. A C call is `FfiCall(thunk, pack)` in MIR: `flatten`
   inlines a math thunk and turns its `Callee::Foreign` into `FStmt::Math`.
   `f32.abs` now calls `fabsf` (it went through `f64`, which cost Metal).
   `tests/gpu.rs` runs `tests/gpu/math_harness.c` against `run/gpu_math`
   (4e-7 relative for f32, 1e-13 for f64). The interpreter refuses C calls,
   so gpu_* programs fail `dovy interpret` (as on main). gpu row 36%,
   5.4 at 80%.
   Shared memory and `sync` (22 Dec): `thread.shared<T>(n)` and
   `thread.sync()` (methods of `gpu.Thread`, which got a `cpuState`
   field). CPU: the launcher (both compilers, `kernel::block_calls` /
   `blockCallsOf`) sees `thread.sync()` / `thread.shared<` in the kernel's
   text and calls `Device.runBlocks(name, threads, block, syncs, kernel)`,
   which runs a block's threads as fibers meeting at `CpuBlock`'s barrier
   when it syncs; `sync` reached through a helper fails on the CPU with a
   message. GPU: `flatten` intercepts `Thread.sync`/`Thread.shared<T>` by
   name (count must be a constant), skips `Poll` (calling something that
   parks adds preemption points); PTX `addrspace(3)` globals and
   `llvm.nvvm.barrier0`; MSL `threadgroup` arrays with
   `msl::shared_arrays` tracking which pointer locals point into them.
   `tests/gpu/shared_harness.c` runs blocks with POSIX threads and a real
   barrier (`run/gpu_shared`). gpu row 44%, Phase 5 92%, overall 97.0.
   Own kernels (22 Dec): `std/gpu/kernels.dovy` (`gpu.matmul`,
   `softmaxRows`, `layerNormRows`; kernels declared in the gpu package
   itself name its types without `__gpu.`, `gpu_prefix`/`gpuPrefixOf`),
   `tests/gpu/own_harness.c` + `block_threads.h`. gpu row 50%, 5.4 81%,
   overall 97.1.
   Attention (22 Dec): `gpu.attention` / `attentionBackward` in
   `std/gpu/kernels.dovy` (online softmax over 16-key shared tiles, dq per
   query row, dk/dv per key row; ~17 KB threadgroup each),
   `tests/gpu/attention_harness.c`, `run/gpu_attention`. gpu row 58%.
   Vector math in @Fused (22 Dec): f32 `exp`/`tanh` as templates (Dovy
   loop + MLIR arith, constants by bits) in `fused.rs` and `fused.dovy`,
   bits equal to tensor's `expLanes`/`tanhLanes`; 66 -> 23 ms on 4M
   values. MLIR row 37%, 5.4 82%, overall 98.8. Incremental fuzz fix on
   `setters_lazy_fields` landed (`reuse_body`, inferring + unstarted read).
   Then f32 `log`/`log1p` templates too (MLIR row 40%), and the fuzz fix
   for `run/wrap_call_site` (annotation fingerprint drops the cache).
   Next in the row: the Metal launch (needs a Mac), Dovy's own kernels
   (attention next), vendor bindings;
   then the MLIR backend row.
19. **Dovy as a Java library, spec 15.5** (lane 8's cloud thread, 20 Dec;
   branch `claude/friendly-wozniak-5xw0d6`; roadmap Phase 7 row, 30%).
   Done, in both compilers: `[lib] type = "java"` and `[lib.java]` (group,
   artifact, release >= 22; `dovy_pkg::manifest::JavaConfig`,
   `Manifest.javaGroup`/`javaArtifact`/`javaRelease`). Design: no per-type C
   code. `crates/dovy_cli/src/java.rs` = `compiler/src/driver/java.dovy`
   reads the `@Export` functions and values and generates (1) a Dovy glue
   file `<java>/<lib>.dovy` with a reader/writer per value and composite type
   and, per function, `__javaBody<n>` plus the C wrapper
   `@Export("dovy_java_<lib>_<n>") fun __java<n>(input: Ptr<u8>?, length: Int): Ptr<u8>?`
   and `dovy_java_<lib>_free`; (2) the Java sources: `<Class>` (static
   methods), a record per value, `<Class>Exception` (checked, `Err`),
   `<Class>Failure` (unchecked), `<Class>Native` (loads the library, one
   downcall handle per function, the wire reader `In`/writer `Out`, helpers
   per composite type). The wire format and `__call` (copy in, run under
   `catchFailure`, answer = length, status 0/1/2, payload, `malloc`ed) are
   `std/javalib/javalib.dovy` (`Reader.getX`/`Writer.putX`; named `javalib`
   so spec 15.5's future `import java` keeps its name). In a Java library
   `@Export` goes to Java and only `__java*` functions to C:
   `ProjectScope.java_module` (the layout's scope column is 2), checked in
   `foreign.rs`/`foreign.dovy`. Build: `clib::build`, then `java::build_jar`
   (`javac --release N`, the native library under
   `META-INF/native/<target>/`, the pom in `META-INF/maven/`), at
   `target/<profile>/java/<artifact>-<version>.jar` with the `.pom` beside
   it. JDK: `DOVY_JAVA_HOME`, `JAVA_HOME`, else `javac` on the PATH, must
   be 22+. The container's preinstalled JDK is 21; `openjdk-25-jdk-headless`
   was installed with apt (`/usr/lib/jvm/java-25-openjdk-amd64`), and the
   tests probe `/usr/lib/jvm` for a 22+ JDK and skip without one. Tests:
   `tests/java.rs` (the shared library/program in `tests/javacommon/`),
   `tests/selfhost_java.rs` (same unit files and layout, same Java sources
   and pom, the Java program passes on dovyc's jar, dev and release),
   `run/javalib_wire.dovy` (the exact bytes). The Java NATIVE template is
   one text in both compilers (`%NAME%` placeholders; in Dovy a raw string
   right after `r"""`, since the raw string keeps its line breaks).
   Exported enums without payloads are Java enums (the ordinal as an `i32`
   on the wire). On 20 Dec the coordinator moved this lane to Dovy-UI
   (5.5) before the rest; this work is committed and merged as it stands.
   22 Dec (the Android lane's session, `claude/compassionate-goldberg-6n6pn1`), in both
   compilers: (a) JNI glue: `release` 17 to 21, or an Android target, makes `<Class>Native`
   the `NATIVE_JNI` template (loading `lib<name>` then `lib<name>_jni`, from
   `dovy.library.<artifact>`'s directory, the jar's cache directory, or `System.loadLibrary`
   on Dalvik) plus the shared wire classes (`WIRE_START` splits the FFM template); the C
   glue (`jni_glue`/`jniGlueOf`, one native `callNative(index, byte[], size)`) is built by
   `jni_library`/`jniLibraryOf` with the target's C compiler beside the library
   (`-l<name>`, rpath `$ORIGIN`/`@loader_path`) and put in the jar; Dovy code never sees a
   JNIEnv (a Dovy export runs on a fiber of a pool thread). `tests/java.rs` runs it on the
   oldest JDK (`jdk_from(17)`, JDK 21 here). (b) Exported `shared class`es (`Ty::Class`,
   `Kind::{Constructor, Method, StaticOf, Drop}`): a `shared class __JavaHandles<C>` per
   class in the glue, the Java class `AutoCloseable` with a `Cleaner` (`<Class>Native.Cleaning`),
   drop functions after all others. Non-shared classes are refused (a shared table cannot
   hold them), as are methods named close/handle/read/write. (c) Lists of `Int`, `i64`,
   `i32`, `i16`, `f64`, `f32` have an array form (`java_methods`/`javaMethodsOf`), the same
   wire, bulk copies in `In`/`Out`. (d) `dovy publish --maven` (`maven.rs` =
   `driver/maven.dovy`; `--repository`, `--sign`, `--no-build`; `[lib.java] repository`;
   `dovy_pkg::http` for GET/PUT; MD5 through `aws_lc_sys::MD5`, `crypto.legacy` in Dovy);
   tests publish to a directory (gpg-signed too), to a local HTTP server in the test
   (`javacommon::maven_server`), and compare both compilers' layouts. (e) A Kotlin caller:
   `editors/gradle-android` `kotlinCallsADovyJavaLibrary` (release 17, JNI, JDK 21).
   (f) `[lib.java] targets`: the build cross-builds each other target with itself and
   `DOVY_JAVA_NATIVE_ONLY=1` (stops after the C library and JNI glue), `build_jar`/
   `buildJavaJar` take `(target, files)` pairs; dovyc reads the target's runtime from
   `<runtime>/<target>` (where `dovy build --target` extracts it, `.dovy-build/<t>/`).
   Tested with linux-arm64 only where the dovy carries its runtime: build it with
   `DOVY_RUNTIME_TARGETS=aarch64-unknown-linux-gnu`, and apt `gcc-aarch64-linux-gnu
   libc6-dev-arm64-cross qemu-user` (the test runs the Arm library under qemu).
   Row 30% -> 80%.
   (g) Phase 8 "mobile library targets" row, 0% -> 20% (Phase 8 8% -> 11%, overall
   97.2 of 126.2): an Android target in `[lib.java] targets` makes the classes JNI
   everywhere and writes `<artifact>-<version>.aar` (`build_aar` / `buildJavaAar`:
   classes.jar without META-INF/native, `jni/<abi>/`, AndroidManifest.xml minSdk 26,
   R.txt, proguard.txt keep rule); the desktop natives stay in the jar. Every Java
   library writes `java/kotlin/<pkg>/<Class>.kt` (`kotlin_interface` /
   `kotlinInterfaceOf`): top-level functions with Kotlin types, `kotlin.Result`
   for a `Result`, array forms. Tests: java.rs `..._writes_an_aar` and selfhost_java
   (dovyc's AAR equal to dovy's) use `stand_in_ndk` in tests/javacommon (the system
   clang against /usr/aarch64-linux-gnu, JDK's jni.h; links shared libraries only,
   so nothing runs on Android) and need a dovy built with
   `DOVY_RUNTIME_TARGETS=aarch64-linux-android,...`; the Gradle plugin's
   KotlinInterfaceTest compiles the generated .kt and calls through it.
   Owner-only / needs other hardware: the AAR on a real device or emulator (needs
   dl.google.com for the NDK and SDK, still blocked here); the iOS .xcframework and
   its Swift interface need a Mac (no Swift toolchain here: download.swift.org is
   blocked too); C++ bindings are not started.
   (h) Callbacks and ByteBuffer (row 80% -> 90%): a function-type parameter is
   `Ty::Fn`/`J_FN` with interface `<Fun><Param>`; Java registers it per call in
   `<Native>.Callbacks` (id table, `dispatch(long, byte[])`, rethrow of what it
   threw); Dovy's closure calls `javalib.__callback(id, w)` through one C function
   installed once by `dovy_java_<lib>_dispatch`: an FFM upcall stub (answer copied
   to malloc) or the JNI glue's `dispatch_c` (AttachCurrentThreadAsDaemon). Needed
   a checker fix in both compilers: a shared class field may hold a
   `@Convention(C)` pointer (cfn looked up before check_shared; dovyc's
   Collector.shareable). `Bytes` params get a `ByteBuffer` overload: direct ->
   wire length -1 + address + length, Dovy reads via `pointerAt` (an address read
   back from memory as a Ptr<u8>, no int->ptr intrinsic exists); JNI's address via
   the glue's `bufferAddress`; `reachabilityFence` after the call.
   The iOS .xcframework and its Swift interface are left for a Mac lane (no
   Swift toolchain or Xcode here).
   (i) C++ bindings, 15.6 (Phase 8 mobile/C++ row 20% -> 35%):
   `import cpp "x.hpp" as x`, `crates/dovy_cli/src/cppbridge.rs` and
   `compiler/src/driver/cppbridge.dovy` (same text byte for byte; each its own
   cache key), helpers in `std/cppbridge` (error slot, length-prefixed
   strings/lists from malloc). clang++ `-ast-dump=json` of a one-line
   `#include` file, with `-include-pch` of a PCH made from the header's own
   `#include <...>` lines (146 MB of JSON for `<string>` becomes 0.5 MB; when
   the PCH fails, a conditional include, the full dump is read). Only the
   header's own decls: clang names a node's file only when it changes from the
   last location printed anywhere, so `track`/`trackRest` follow every loc and
   range in order. Shims: `extern "C"` per function with a `uint8_t **` error
   out-param, try/catch -> `what()`; classes as `pub(read) class X(var handle)
   : Closeable` (delete in close, which runs at the last reference too).
   Bindings are `unsafe` (spec 15.9). Links the shims' object and -lstdc++
   (-lc++ on Apple). Tests: conformance `run/cpp_import` and
   `errors/cpp_import` (header copied beside each), selfhost_unit's `bind/cpp`
   fixture. Not tested: macOS, Windows, cross builds (the PCH and target flags
   should work but are unverified).
   Left (recommended order; the C++ items but callbacks done in (k)):
   callbacks (`std::function`); a Java callback calling its library again (untested: the carrier is inside
   a C call); Maven Central's portal upload (a bundle POST, not PUTs);
   macOS/Windows runs of the Java library.
   (j) Windows and Kotlin (22 Dec): `[lib.java] targets = ["windows-x64-gnu"]`
   cross-builds `mt.dll` and `mt_jni.dll` from Linux (mingw-w64, rustup target
   x86_64-pc-windows-gnu, a dovy built with
   DOVY_RUNTIME_TARGETS=x86_64-pc-windows-gnu). Two fixes, both compilers: the
   glue is compiled against a `jni_md.h` written for the target when the JDK
   has no `include/<os>/jni_md.h` (a Linux JDK has only `linux`); the loader
   tries `META-INF/native/<os>-<arch>-gnu/` after `<os>-<arch>/`, since Java's
   `os.name` gives `windows-x64`. Test `a_java_library_jar_carries_windows_natives`
   (skips without that runtime). Not run: wine 9 aborts in this container
   ("free(): invalid pointer", even a mingw C hello), and api.adoptium.net is
   blocked, so no Windows JDK. macOS: no SDK here (Apple's licence), left for
   the Mac lane with the .xcframework. Kotlin runs: the Gradle plugin's
   KotlinInterfaceTest (needs DOVY=<path to dovy>, else 2 of 4 skip) calls the
   library from Kotlin, callbacks included; all 10 plugin tests pass.
   (k) C++ bindings, second part (22 Dec; mobile/C++ row 35% -> 50%, Phase 8
   14% -> 16%, overall +0.3 units: 99.5 on top of main's 99.2), both compilers, same text:
   every handle is now a heap `std::shared_ptr<T>*` (`dovy_cpp_hold`, which
   reports a null pointer given back; a message the shim reports itself
   starts with U+0001 and `cppbridge.__check` gives it without "the C++ code
   threw"). Enums: `@Layout(C) pub enum X: c.Int`, crossing as `Int(x.raw)`
   and back through `X.fromRaw(i32(r)) ?? fail(...)`. `std::shared_ptr` taken
   by value or const ref, and given back. Explicit template instances
   (`ClassTemplateSpecializationDecl` at the top level, `FunctionDecl` with
   `TemplateArgument` inside a `FunctionTemplateDecl`) named by an alias or
   `BoxInt`/`twiceDouble` (`instance_name`; clang spells `std::string` as
   `std::basic_string<char>`, normalized). Inheritance: a class that others
   derive from has `pub trait XLike { fun asX(): X }`; derived classes
   implement every ancestor's trait, get `asX()` (an upcast shim
   `dovy_cpp_<pkg>_up<i>_<j>` making a new shared_ptr of the base) and the
   ancestors' methods not hidden, forwarding to `asX().m(...)`, so C++'s
   virtual dispatch runs; parameters of such a class take `any XLike`. Each
   class has `internal static fun __of(h)` (`pub(read)` keeps even sibling
   classes from the constructor). `dovy bind cpp HEADER [--as N] [-o DIR]
   [-I DIR]` writes `<N>.dovy` and `<N>.shims.cpp` (default
   `bindings/<stem>/`) through a temporary cache. Tests: conformance
   `run/cpp_types`, `errors/cpp_types`, the selfhost_unit fixture
   `bind/cpptypes` and `dovyc_binds_a_cpp_header_as_dovy_does`. Left:
   callbacks (`std::function`), downcasts, write-through references and
   pointers, a diamond base (an ambiguous upcast would not compile in the
   shim), cross builds and macOS/Windows runs.
   (l) C++ callbacks, overriding, downcasts (22 Dec; row 50% -> 58%, Phase 8
   16% -> 18%, overall 99.5 -> 99.6; cache keys "dovy-cppbridge 4" and
   "dovyc-cppbridge 4"), both compilers, same text: a `std::function<R(A..)>`
   parameter (by value or const ref) is `shared (A..) -> R`; the package gets
   per callback type k (`Found.sigs`, in first-use order) a `shared class
   __Callbacks<k>` in a `lazy let` (add/get/drop by number) and trampolines
   `__call<k>(id, ...)` / `__drop<k>(id)` passed as `@Convention(C)`; the shim
   wraps them in `dovy_cpp_<pkg>_fn<k>(id, call, drop)`, a lambda holding a
   `shared_ptr<dovy_cpp_keep>` whose destructor calls drop. Callback types:
   Int/Bool/f64/String (strings out of Dovy via `cppbridge.__giveString`,
   freed by `dovy_cpp_unstr`)/bound enums/Unit result. `implement`: for a
   class with virtual functions (own and inherited, nearest first, pure ones
   required, `final` ones skipped), a shim subclass `dovy_cpp_<pkg>_sub<i>`
   (`using Base::Base;`, a `std::function` slot per method, the override
   falls back to `Base::m` when the slot is empty) and one
   `implement`/`implement2` per public constructor (an implicit default one
   counts). Downcasts: `D.fromB(v: any BLike): D?` for polymorphic D and B,
   via `std::dynamic_pointer_cast`. Tests: `run/cpp_callbacks`,
   `errors/cpp_callbacks` (a `var` captured, a pure function missing, a
   wrong result type), and `dovyc_binds_a_cpp_header_as_dovy_does` compares
   the callbacks header too. Left: callbacks over bound classes, a failure
   inside a callback aborts (it cannot cross into C++).
   (m) C++ results, optionals, vectors of classes (22 Dec; row 58% -> 64%,
   Phase 8 18% -> 19%, overall 99.6 -> 99.7), both compilers, same text: a
   function whose qualType does not end in `noexcept` has `throws` and its
   binding gives `Result<T, cppbridge.CppError>` (`CppError(text, type)`,
   `__thrown(cppE)`; the shim's catch writes `type NUL what()` through
   `dovy_cpp_threw_typed`, the type demangled by `abi::__cxa_demangle`, or
   MSVC's name without `class `); the implicit constructor and `implement`
   always give a `Result`. `Ty::Opt` (CT_OPT): a `_has` flag plus the inner
   value in, a length-prefixed one-element buffer (or a handle) out, null
   when empty; the C++ type inside is rebuilt from the bound type
   (`opt_inner`), since clang spells it relative to its namespace.
   `Ty::Objs` (CT_OBJS): a `std::vector` of a bound class (copies, via
   `dovy_cpp_objs`) or of `shared_ptr`s (`dovy_cpp_shareds`), handles
   through `cppbridge.__holdHandles`/`__takeHandles`, results via
   `dovy_cpp_hold_all`. Tests: `run/cpp_results`, `errors/cpp_results`; the
   older cpp tests use `?`. Note: `dovyc_migrates_python_as_dovy_does`
   failed once under the parallel selfhost_unit run and passed alone.
   (n) C++ operators, unique_ptr transfer, namespaces, maps (22 Dec; row
   64% -> 76%, Phase 8 19% -> 21%, overall 99.7 -> 99.9; cache keys
   "dovy-cppbridge 5" / "dovyc-cppbridge 5"), both compilers, same text.
   Operators (`op_method` / `cppOpMethod`): member, friend (FriendDecl) and
   free operators whose first operand is a bound class become methods
   (`add`..`shr`, `neg`, `bitNot`, `lessThan`, `equals`, `get`, `call`),
   `unsafe` and giving a `Result` like the others; the class implements no
   operator trait (27 Dec, cache keys 6), and a C++ `show` is `show2`, since
   `print` calls `show()` from safe code. Ownership: every
   object Dovy makes is held through `dovy_cpp_own` (a shared_ptr whose
   deleter `dovy_cpp_owner` can be released); a `unique_ptr` param (value or
   `&&`) is `dovy_cpp_take<T>(h)`, which refuses with std::logic_error when
   the object came from a shared_ptr or has use_count > 1, and the Dovy
   object's `__taken()` (shim `given`) closes it after the call. Namespaces:
   `Index.ns` + `candidates` look up a short name innermost namespace
   first; clashing record names get numbers (`Point2`), enums too; the
   package ends with `// namespace geo::detail: Point2 as Point, ...`, and
   `import cpp "h.hpp::geo::detail"` (add_bindings) writes a package of
   `pub import`s from that line (default name: the last segment, ast.rs /
   packages.dovy). Maps (`Ty::Map` / CT_MAP): keys and values cross as two
   lists (`dovy_cpp_map`, `dovy_cpp_pair` out, `cppbridge.__part`/`__zip`);
   alias-typed maps are not handled. Tests: `run/cpp_more`,
   `errors/cpp_more`, cpp_more in `dovyc_binds_a_cpp_header_as_dovy_does`.
   Left in the row: the iOS xcframework (Mac), the AAR on a device; for C++,
   references written through, callbacks with bound classes, cross builds.
   (o) Phase 8 row 1, ROCm (22 Dec; row 0% -> 10%, Phase 8 21% -> 23%,
   overall 99.9 -> 100.2): crates/dovy_codegen_gpu/src/amdgpu.rs moves the
   NVPTX IR to amdgcn-amd-amdhsa (text pass, like host_ir): sregs ->
   llvm.amdgcn.workitem/workgroup.id and the dispatch packet (block size
   i16 at 4/6/8, grid in threads i32 at 12/16/20), barrier0 -> s.barrier
   between workgroup fences, allocas in addrspace(5) cast to flat, byval
   params -> `ptr addrspace(4) byref`. llc + ld.lld per arch (ARCHS, on
   threads), embedded as `gfx90a:<base64>;...` in a third stub
   `__kernelHsaco_name` (both compilers' stubs; dovyc still writes no GPU
   code, so selfhost_lower now skips the `__kernel*` stubs, which failed
   there before). std/gpu: KernelCode.hsaco, `Cuda.openHip` (the same
   class, HIP's names; table slot 16 = 1 marks HIP for describeStatus),
   `Device.openRocm`, `best()` tries it after CUDA, `DOVY_HIP_LIBRARY`.
   Test: `kernels_compile_to_amd_code_objects_and_run_through_rocm`
   (tests/gpu/hip/standin.c plays a gfx90a GPU and runs the host form;
   tests/gpu/hip/rocm.dovy + .out).
   (p) WebGPU (22 Dec; row 10% -> 18%, Phase 8 23% -> 25%, overall
   100.2 -> 100.4): crates/dovy_codegen_gpu/src/wgsl.rs, written only to
   DOVY_EMIT_KERNELS (`name.wgsl` / `name.wgsl.txt`), not embedded (no
   stub: a browser program needs the wasm target first). Model: binding 0
   `array<atomic<u32>>` holds every slice (host packs from byte 16,
   16-aligned), binding 1 the args words (8 bytes per scalar, slice =
   address + count, Bytes rounded to 8, then threads), binding 2 an
   atomic<i32> the host sets to i32 max, failing threads atomicMin their
   index; addresses are i32 with DOVY_PRIVATE (0x2000_0000) / DOVY_SHARED
   (0x4000_0000) tags, loads/stores via dovy_ldw/stw/stsub; ints in i32
   (I64 within 32 bits, else the thread fails; 64-bit constants past 32
   bits refuse the kernel); `override dovy_block_size`. Barriers refused
   (WGSL uniformity). Test `kernels_compile_to_wgsl_and_run_on_webgpu_as_
   on_the_cpu` runs tests/gpu/webgpu/run.js (node + playwright, NODE_PATH
   from `npm root -g`, chromium --enable-unsafe-webgpu on an
   http://localhost page).
   (q) Vulkan (22 Dec; row 18% -> 26%, Phase 8 25% -> 27%, overall
   100.4 -> 100.6): crates/dovy_codegen_gpu/src/spirv.rs translates the
   WGSL with naga 31 (dependency, features wgsl-in + spv-out; LLVM's
   SPIR-V is OpenCL-flavoured, which Vulkan drivers refuse), block size
   fixed at 64 and patched over OpExecutionMode LocalSize at launch
   (`set_block_size`). Written to DOVY_EMIT_KERNELS as `name.spv`, not
   embedded. Test `kernels_compile_to_spirv_and_run_on_vulkan_as_on_the_
   cpu`: spirv-val --target-env vulkan1.1, then tests/gpu/vulkan/run.c
   (cc -lvulkan) on lavapipe. The container needs `apt-get install -y
   mesa-vulkan-drivers spirv-tools libvulkan-dev` (skips without).
   (r) Vulkan launch (22 Dec; row 26% -> 34%, Phase 8 27% -> 29%,
   overall 100.6 -> 100.8): 4th stub `__kernelSpirv_name` in both
   compilers (base64 SPIR-V, or `!reason`), KernelCode.spirv;
   std/gpu/vulkan.dovy (new std file, listed in crates/dovy_cli/src/
   stdlib.rs and compiler/src/driver/stdlib.dovy): `Vulkan` dlsyms the
   loader, one host-coherent mapped heap (first-fit free list, offsets
   from 16), args and failed buffers bound once in one descriptor set,
   pipelines cached by name/block. `Device.openVulkan()`; not in
   `best()` (32-bit ints). Test `a_program_runs_its_kernels_on_vulkan`
   (tests/gpu/vulkan/vulkan.dovy + .out, first line is the device).
   dovyc builds embed the same SPIR-V since (t). Next: WebGPU from a
   page once the wasm target exists.
   (s) GPU tests no longer skip silently (23 Dec): `DOVY_GPU_REQUIRED`
   (vulkan, webgpu, amdgpu, ptx, metal, clang, all) turns a skip of that backend
   into a failure (`skip()` in crates/dovy_cli/tests/gpu.rs). CI's
   linux-x64 job installs mesa-vulkan-drivers, libvulkan-dev, spirv-tools
   and Playwright's Chromium, and sets vulkan,webgpu. The cloud
   environment "dovy" (saved for this repository) has a setup script
   installing mesa-vulkan-drivers libvulkan-dev spirv-tools vulkan-tools;
   sessions on Default must apt-get them themselves.
   (t) dovyc writes GPU code (23 Dec), every form byte for byte the Rust
   compiler's: `compiler/src/gpucode/` = dovy_codegen_gpu (flat.dovy =
   lib.rs, ptx, amdgpu, structure, msl, wgsl; embed.dovy = kernels.rs).
   build.dovy compiles kernels after `optimize(program)` (Rust compiles
   them after its MIR passes too) and patches the stubs. SPIR-V: dovyc
   runs naga's CLI (`cargo install naga-cli --version 31.0.1 --locked`,
   or DOVY_NAGA) with `--spirv-version 1.3 --shader-stage compute
   --entry-point NAME` on the WGSL with the block size made a const 64:
   identical to the crate's output. Without naga, dovyc embeds "!... not
   installed". Keep NAGA_VERSION (embed.dovy) and CI's cargo install in
   step with Cargo.lock's naga. Test crates/dovy_cli/tests/selfhost_gpu.rs
   (DOVY_EMIT_KERNELS from both, files compared, outputs, refusals;
   DOVY_SELFHOST_ALL=1 adds steps/tensor/attention: 1,833 files identical
   on 23 Dec). CI installs naga-cli and requires it (DOVY_GPU_REQUIRED
   naga). dovyc has no kernel cache (Rust's ~/.dovy/cache/kernels).
   Roadmap Phase 8 row 1 at 42% (Phase 8 31%, overall 101.8 units after merging main).
   (u) Android with a real NDK (23 Dec): on the "dovy" environment
   dl.google.com IS reachable: NDK r27c and SDK (platform 35, build-tools
   35, platform-tools) unzip into /opt/android (not in the setup script:
   ~2 GB). The first real link found two bugs on main, both fixed: the
   runtime's getentropy (Android has it from API 28; the runtime links for
   26) now uses syscall(getrandom) on Android, and ui/core hotpatch.dovy's
   hotSymbol had no android/ios variant. `cargo test --test android` then
   passes 6/6 with ANDROID_NDK_HOME=/opt/android/android-ndk-r27c and
   DOVY_RUNTIME_TARGETS=aarch64-linux-android,x86_64-linux-android in
   cargo build; `ui/shell-android/apk.sh -a x86_64 -a arm64-v8a -o
   hello.apk ui/examples/hello-android` builds a signed, 16 KiB-aligned
   APK (no emulator here: no /dev/kvm).

18. **Rust crates, spec 15.4** (cloud thread, 20 Dec, after the ML lane;
   `crates/dovy_cli/src/rustbridge.rs`, `compiler/src/driver/rustbridge.dovy`,
   the generator `compiler/src/driver/rustbridge_gen.rs` both compilers
   embed and build with `rustc` into `target/<profile>/rust/gen`,
   `std/rustbridge/rustbridge.dovy`, test `crates/dovy_cli/tests/selfhost_rust.rs`).
   Roadmap: Phase 7 row 15.4 at 60% (its weight 8% also covers JavaScript
   interop for `wasm32-web`). Done, the same in both compilers:
   `[rust-dependencies]` (Cargo's keys, copied into the bridge crate's
   `Cargo.toml` with paths made absolute) and `[rust] version` (`system`,
   the installed release, or one in `~/.dovy/cache/rust`, which
   `fetched`/`rsFetched` downloads: rustc, cargo and rust-std, pinned by
   the hash of the release's index; rustup is not used); `dovy add --rust` / `rust:<crate>` (`cargo add` in a
   scratch crate finds the version, the entry is written in a fixed key
   order, the toolchain pinned, the graph resolved) and `dovy remove
   --rust`; `Cargo.lock` kept as `rust` entries of `dovy.lock`; the
   bridge crate in `target/<profile>/rust/bridge`, documented by rustdoc's
   JSON (`RUSTC_BOOTSTRAP=1 cargo rustdoc -- -Z unstable-options
   --output-format json`, format 57 with Rust 1.97), built with `cargo
   rustc --release --locked -- --print native-static-libs`, then prelinked
   to `rust/dovyrs.o` with only `dovyrs_*` global (`ld -r`, `objcopy`:
   the bridge's std would clash with the runtime's `rust_eh_personality`);
   plain functions over numbers to 64 bits, `isize`/`usize`, `bool`,
   `char`, `&str`, `&String`, `String`, `()`, `Option`, `Result` (as
   `Result<T, RustError>` with `Display` text and type); panics caught and
   failing the fiber with message and place; a stamp so nothing reruns.
   ABI: `dovyrs_<package>_<n>(params, ret: *mut i64) -> i32`, results in
   8-byte slots, status 0/1 (Err: text at slots 0-1, type at 2-3)/2
   (panic: message 0-1, place 2-3)/3 (a failure of the bridge or of a
   Dovy callback: message only).
   Second slice, 26 Dec (branch `claude/eco-security-a9ccbe`): everything
   else a crate's API holds. Lists, handles and callbacks go through a
   buffer of words (`Writer`, `Reader` in `std/rustbridge`, `DovyIn`,
   `DovyOut` in the generator's PRELUDE and RUNTIME); a handle is a
   `DovyObj` with a borrow flag, its thread, and a lease on what it
   borrows. `[rust-instances]` names generic instances. When `rustc`
   refuses a bridge function, the driver runs the generator again with
   `-refused errors.txt` (at most 8 times), which leaves it out and
   lists it. macOS prelinks with `cc -r -exported_symbol`. Test crate and
   program: `crates/dovy_cli/tests/rustkit/`. To try real crates, make a
   project with them and read the `Not bound yet` list at the end of
   `target/dev/rust/__rust_<crate>.dovy`. Dovy types cross
   to serde as `DovyDoc<N>` (`SERDE` in the generator): their JSON, and
   the shape of the type that `std/rustbridge/serde.dovy` writes. Next, in
   order: iterators that borrow from a generic
   type; how generics work: `template_of` in the generator writes a generic
   Dovy function, `emit_group` a generic class of them, `generics.txt` says which instances exist, and `with_uses`
   (`rsBridgeAgain`) compares it with the lowered program and builds again;
   `crates.txt` beside it lists the crates linked, for the bill of
   materials (`linked_crates`/`rsLinkedCrates`);
   on musl the bridge links Rust's own `self-contained/libunwind.a`, copied
   beside it. To test on Linux from the Mac: `rust:1-alpine`, offline, with
   the Cargo registry mounted and a writable copy of the sources (no
   `clang` there, so no release builds);
   Left: WebAssembly. On Windows the bridge is Cargo's archive
   (`dovyrs.lib`), with `rust_eh_personality` renamed for MinGW (the
   runtime has none with MSVC);
   `native-libs.txt` holds one linker argument a line, the `-L` of crates'
   build scripts included. Check it with a CI probe on windows-x64
   (`selfhost_rust`; for MinGW, `DOVY_TEST_CROSS=windows-x64-gnu` with
   `DOVY_RUNTIME_TARGETS=x86_64-pc-windows-gnu`). To link for MinGW on the
   Mac, `zig cc -target x86_64-windows-gnu` serves as `DOVY_LINKER`.
   A simple function is called through its
   `dovyrs_leaf_*` twin: the generator runs again after the build with
   `-built bridge.ll` and picks those that call nothing, have no loop and
   no `alloca` (`leaves`); lowering calls them with no thunk. Methods and
   functions that may panic still cost 30 to 75 ns. Linux from macOS works (both
   compilers, musl and glibc, dev and release): the test
   `both_compilers_build_rust_for_another_machine` runs where
   `DOVY_TEST_CROSS=linux-arm64-musl` is set, with a `dovy` built with
   `DOVY_RUNTIME_TARGETS`, LLVM's `clang`, `ld.lld` and `llvm-objcopy` on
   the PATH, a Rust that has the target's standard library, and
   `DOVY_SYSROOT_LINUX_ARM64_MUSL` (its files and Rust's std can be copied
   out of the `rust:1-alpine` image).
   The older `import rust "serde"` line of the errors test
   `c_import` became an `import java` line, as Rust is now imported.
   State: the second slice is complete and tested (selfhost_rust, on macOS
   and in both build modes); start from "Next" above.

   **Python packages in one step, spec 15.3** (same branch, 26 Dec; Phase 7
   row at 85%): `crates/dovy_cli/src/python.rs` (`add`, `remove`, `run`,
   `uv*`) and `pystubs.rs`; `compiler/src/driver/pyadd.dovy`,
   `pyuv.dovy`, `pyenv.dovy`, `pystubs.dovy`; both run
   `compiler/src/driver/pystubs_gen.py`, which writes stubs from a
   package's source and answers `dovy add`'s questions about types.
   `dovy check --python-types` is `report` of `pystubs.rs` and
   `pytypes.dovy`; packages from Git are `git_wheel` of `python.rs` and
   `pygit.dovy` (`DOVY_UV=<uv>` runs their test through uv);
   `typed = true` is `typed_module` of `native.rs`. Tests:
   `selfhost_python`. `dovy add --c` is `cadd.rs` and `cadd.dovy`, tested
   in `selfhost_cbuild`; the choice of Dovy's own library (15.10) is
   `add_native` of `python.rs` and `pyAddNative`. What is left is in the roadmap row.

19. **Dovy-AI: data science bindings, then `gpu`** (cloud thread, 20 Dec,
   the Rust lane's thread, branch `claude/upbeat-tesla-kdxfpj`; the
   coordinator's order: the Jupyter, XGBoost/LightGBM and Hugging
   Face/ONNX rows of 5.4's bindings group to 100%, then the `gpu` row).
   Stays out of the ml-gaps lane's files (MLIR backend, autodiff).
   Done: `packages/xgboost` and `packages/lightgbm` (C APIs, typed
   `Params` as in `python.*`, early stopping that keeps the trees up to
   the best round, importances, save/load, the library's message on every
   error) and `packages/onnxruntime` (the `OrtApi` table called through
   fixed places of API version 17, no header; sessions from file or
   bytes, ports, `f32`/`i64` feeds; `export.dovy` writes `ml` layers as
   ONNX protobuf by hand: dense, activations, Conv2d, pools, BatchNorm2d,
   LayerNorm, self-attention), workspace group `ml-native`; tests:
   `build.rs` `the_native_data_science_packages_pass_their_tests` (5, 4
   and 7 package tests, each skipped without its library) and
   `models_trained_in_python_run_in_a_dovy_binary` (Python-trained models
   served, same predictions). Jupyter: `dovy jupyter compose` (both
   compilers) and completion/inspection through `dovy lsp` in the
   kernel; `python.rs` `a_jupyter_client_runs_completes_and_inspects`
   drives the installed kernel with jupyter_client. `std/ml` layers got
   `pub` on a few constructor settings (kernel, stride, padding, epsilon,
   heads, causal, exact) for the exporter.
   Container setup these tests need (not in the image): the libraries
   from the PyPI wheels copied to /usr/local/lib (`libxgboost.so` with
   its bundled `libgomp-e985bcbb.so.1.0.0`, `lib_lightgbm.so`,
   `libonnxruntime.so` symlinked from the onnxruntime Python package),
   `ldconfig`; `pip install --break-system-packages scipy narwhals
   ipykernel jupyter_client` and the xgboost/lightgbm wheels with
   `--no-deps` for the Python-side tests.
   The kernel's one running process between cells is done (23 Dec, both
   compilers, no JIT: each cell is a shared library the process loads).
   `crates/dovy_cli/src/jupyter_live.rs` = `compiler/src/jupyterlive.dovy`
   (`jupyter host`, `jupyter build`: the cell's source, what it keeps, the
   link), `crates/dovy_hir/src/live.rs` = `compiler/src/lower/live.dovy`
   (type keys, how a cell writes a kept type), `std/jupyter/live.dovy`
   (the process), `crates/dovy_runtime/src/live.rs` (values, `lazy let`s
   and classes by name). The state directory's `session` file is read by
   the compiler that wrote it only: type keys differ between the two.
   Tests: `tests/jupyter_session.py` drives the kernel class with a
   stand-in for ipykernel, over `dovy` (`python.rs`) and `dovyc`
   (`dovyc_keeps_a_notebook_in_one_process`), and the cells of
   `tutorials/17-notebooks.md`. Checked on macOS arm64; the Linux link
   (`linkHost`, `linkCell`, `--whole-archive`) had not run yet when this
   was written: CI's Linux jobs are its first run. Left: Windows and musl,
   which run the earlier cells again; a debug `dovy` needs
   `DOVY_VERIFY_MIR=0` to build `compiler/` in seconds.
   Left in the bindings: Hugging Face pipelines tested against a model with PyTorch
   (download.pytorch.org and the Hub are not reachable from this
   container).
   `gpu` row, first slice (30%): `@Kernel` in both compilers
   (`crates/dovy_hir/src/kernel.rs`, `compiler/src/hir/kernels.dovy`,
   which write the same launcher text byte for byte: change both
   together); the first parameter is `gpu.Thread`, and next to the
   kernel come `launchName(..., on, threads, block = 0)` and the stubs
   `__kernelPtx_name`/`__kernelMsl_name`, whose `@@dovy-kernel:...@@`
   text `crates/dovy_cli/src/kernels.rs` replaces after lowering with
   what the new crate `crates/dovy_codegen_gpu` writes (MIR flattened,
   PTX through LLVM's NVPTX via `llc`/`clang`, Metal source directly;
   `DOVY_EMIT_KERNELS=dir` dumps them). A kernel's file sees `gpu` as
   `__gpu` (an implicit import, never reported unused). `std/gpu/gpu.dovy`:
   devices, buffers, `GpuSlice`, `Args`, the CUDA driver through dlopen.
   Prelude: `CLayout` (generic `Ptr<T>` access) and `annotation Kernel`.
   Tests: `gpu_kernels` in the run and errors suites, in
   `selfhost_lower`'s `WITH_IMPORTS`, and `crates/dovy_cli/tests/gpu.rs`
   (ptxas, Metal as C++ against `tests/gpu/metal/metal_stdlib`, the GPU
   form run on the CPU by `tests/gpu/harness.c` against the fallback, a
   refused kernel; each check skipped without its tool). `ptxas` here
   came from the pip wheel `nvidia-cuda-nvcc-cu12`
   (`site-packages/nvidia/cuda_nvcc/bin/ptxas` copied to
   /usr/local/bin). Decision row of 2026-12-20 in spec/decisions.md: PTX
   through LLVM, not MLIR, since MLIR is the ml-gaps lane's.
   Left in the row: the PTX/Metal code generation in dovyc (dovyc only
   declares the launchers; its builds keep the placeholders), the Metal
   launch (`Device.run` says it is not bound), several dimensions,
   shared memory, `gpu.sync()`, atomics and `math` in kernels, Dovy's own
   matrix-product, attention and normalization kernels, then cuBLAS,
   cuDNN and Metal Performance Shaders bindings; moving the kernels onto
   the MLIR path once the ml-gaps lane's backend can take them.
   7.3 (the coordinator's order after the bindings: items 2, 3, 11, then
   `assertThat`, spec 13.9, Aspects 13.6, items 5-10, then the rest of
   `gpu`). Item 2 at 80% (21 Dec): `crates/dovy_runtime/src/counters.rs`
   (per-worker `Worker::counters`, written with a load and a store by
   their own thread only; `SHARED` atomics for other threads; text through
   `__fs` op 80, `RUNTIME_STATS`, parsed by `std/runtime/runtime.dovy`).
   The pool keeps `allocs[17]`/`frees[17]` at words 51 and 68, which the
   inline alloc/free of both compilers' LLVM backends bump (mirror any
   change in `compiler/src/codegen/llvm.dovy`: `selfhost_llvm` compares
   the text). `sys::process_stats()` for Linux, macOS and Windows. Cost,
   cachegrind instructions with `DOVY_THREADS=1` against the build before
   it: binary_trees +2.0%, words +0.5%, append +0.3%, pipeline 0%,
   channels -3% (the monitor's waiting path moved out of line). Left:
   memory returned to the system, live arenas, foreign-call time, Atomic
   retries, waits by kind, build profile and backend; the interpreter
   answers op 80 with the build info only.
   (26 Dec: item 2 done, the interpreter counts too; row 7.3 at 75%.)
   Items 4 to 10, 26 Dec (monitoring lane, `claude/dovy-jobs-93d646`):
   - `std/metrics/formats.dovy` (OpenMetrics, protobuf, `scrape(accept)`),
     `std/metrics/push`, test `run/metrics_formats`. Not tried with a real
     Prometheus, Grafana or protoc: none is on the Mac.
   - Runtime: `diag.rs` (attach by `SIGURG` + `/tmp/dovy-UID/PID.attach`,
     socket `PID.sock`, one request line, answer = length line + text;
     thread started at the first idle carrier, poll or long wait),
     `sampler.rs` (CPU samples by `SIGPROF`, every fiber's stack),
     `watch.rs` (waits, allocations: `Worker::no_pool` makes compiled code
     call the runtime), `flight.rs` (the ring). Requests: `stats`,
     `stacks`, `cpu start HZ|stop|read`, `waits start|read|stop`,
     `memory start RATE|read|stop`, `flight`.
   - The trace tables now name the drop functions (`drop Type`), hidden
     from traces: the runtime reads a block's type there. Same in dovyc.
   - Tool: `tools/monitor` -> `dovy-monitor`, run by `dovy monitor` and
     `dovy profile` (and dovyc's) from beside the program, or
     `DOVY_MONITOR`; release archives of macOS and Linux, not the deb/rpm.
     Test `cargo test -p dovy_cli --test monitor`.
   - `profile wall` is the tool's own (it asks `stacks` again and again);
     `waits` also records `carrier` (ready to running) and `holder`.
   - `[profile] flight-recorder` (27 Dec) is packed by both manifests
    (`Manifest.recorder`), carried in the last header word of every trace
    table and read by `trace::recorder()`; it is in dovyc's cache keys.
   - 27 Dec: the recorder samples allocations (`flight::pick`: carriers
     leave the inline pool until one of the next 64 is noted) and a program
     reads its own record (`__fs` op 82, `flight::since(after)`), which
     `otel.install(..., profiles = true)` sends (`std/otel/profiles.dovy`,
     `run/otel_profiles`); never tried against a real collector.
   - A failing block cancels the tasks its collections hold: handlers put
     `dovy_rt_tasks_failing(-1)` and back around the release of a value
     whose type can hold a task (`Lower::holds_task`; dovyc `holdsTask`);
     `dovy_rt_fiber_join` then cancels first (`run/failing_holder_cancels`,
     `run/http_failing_owner`).
   - PAUSED 27 Dec by the owner's decision (language work first). Next when
     it resumes: remote access to the diagnostics (item 5: endpoint with
     mTLS or a token, `--remote`), then what the rows leave open.
  - Left: what the item rows of 7.3 say. Seen on the way: a fiber that
     takes a `shared` lock again at once starves the one that waits (no
     hand-over after a time).
   - The scheduler's ticker wakes the sleepers of a carrier whose fiber
     computes (`run/sleep_beside_work`): before, `sleep(2ms)` on such a
     carrier lasted until that fiber parked. A carrier waits on the stack
     of the fiber that parked last; `idle_sp` lets `stacks` and the lock
     profile see that fiber.
   Item 3 at 90%: `metrics.runtime()` (a flag on `Registry`; `render`
   and `snapshot` are `@ParksLocked` because they read `runtime.stats()`
   under the registry's lock) and `runtimePoints`/`renderPoints` in
   `std/metrics`; `Server(metrics = true)` passes the flag to `Listening`,
   whose `serve` adds `GET /metrics` (`metricsRoute`). Names follow
   spec 20.10 (`dovy_cycle_collector_*`, `dovy_fibers{state}`,
   `dovy_scheduler_run_queue{carrier}`, `dovy_lock_*`). Dashboard and
   alert rules in `tools/monitoring/` (not loaded into a real Grafana or
   Prometheus yet). Test `run/runtime_metrics`.
   Item 11 at 40%: `bench` blocks compile like tests (`TestDecl.bench`,
   `__test_K`) in both compilers; `dovy bench`/`dovyc bench` reuse the
   test pipeline with `bench` set (release, jobs 1), the runner imports
   `perf` and calls `perf.reportTo(true)`, prints `\x01bench K`, and each
   `measure` prints a `\x01measure` line read back into a table
   (`bench_table` in test.rs, `benchTable` in test.dovy). `std/perf`:
   `measure`, `costOf`, `consume`, `assertNoAllocation`,
   `assertMaxAllocations`, `memoryDelta`, over runtime op 81 (`COSTS`,
   fixed-width counts so reading costs the same every time; "collect"
   runs the cycle collector first; the interpreter answers zeros).
   Tests: `run/perf_measure`, the bench part of `selfhost_test`'s runner
   test. Left: see the roadmap row.
   Fluent assertions (Phase 7 row, 94% on 27 Dec): `crates/dovy_hir/src/assertions.dovy`,
   a fourth prelude file (concatenated in `lib.rs` PRELUDE and in the four
   `["prelude.dovy", ..., "assertions.dovy", "reflection.dovy"]` lists
   of dovyc). Checks are extensions of `Subject<T>` by type. When
   this was written reflection could not run in methods of generic types,
   so `assertThat` (a free function) builds the field-by-field comparer (`__recurse`) as a
   closure the subject carries; subjects made by checks compare by text.
   `softly` uses a `ContextKey`. Test `run/assert_that`.
   26 Dec: `__walk` compares two types by field name, `__Comparing` holds
   the options; a prelude helper that tests `is __SameBy<T>` must read
   `T.name` so that it is expanded per type (an error in a prelude body is
   not shown: the check is only false). Checks for files, JSON and tensors
   are extensions in `std/{fs,json,tensor}/assertions.dovy`, imported by
   name. Tests `run/assert_more`, `run/assert_packages`.
   Your own annotations (13.9, Phase 7 row, 88% on 27 Dec), both compilers:
   `finish(uses)` is run by `quote::finish` / `finishAnnotations` right
   after the wrappers are made, by the `Filler` of `quote` with statements
   (`statements`, `forEach`, `ifElse`, `emits`, `reported`); `read_apply`
   finds it. `emitResource` fills `hir.resources` / `program.resources`,
   which `crates/dovy_cli/src/emitted.rs` / `compiler/src/emitted.dovy`
   write to `<output>.resources/<package>/` with a list `.dovy-emitted`
   (test `emitted`). Snapshots (19.10): the runner wraps each test in
   `__snapshotTest(dir, stem, name)` when a file of the unit names
   `assertSnapshot` or `assertExpands`; the rest is in `assertions.dovy`,
   shared by both compilers (test `snapshots`). A check on a generic type
   is a generic caller that nothing calls: only a check's template is
   expanded for unknown types (`check_templates`, dovyc `checkCallers`).
   Bless one program with a filter (`DOVY_CONFORMANCE_ONLY`) and the
   inventory loses its other rows: rerun `programs_name_existing_sections`
   alone with `DOVY_BLESS=1` and no filter.
   `cargo test -p dovy_hir --test incremental` takes about 20 minutes when
   it passes: it stops at the first program that differs.
   `@Switchable` (13.6, test `switches`): the command reads `[annotations]`
   (`config::switches`, `driver/switches.dovy`) and hands it to
   `hir/switches`; `generate` / `generateWraps` leave out what is off but
   keep it in `wrappers` for `explain` and the editor. `dovy explain
   annotations` is `annotation_list` / `annotationList` there. `dovy explain` and
   `dovy expand` read a file of a project with its project.
   `disabling` and `replacing` in tests (13.6): `swaps.rs` / `hir/swaps.dovy`
   scan the calls of a build of tests, `wrap_function` / `wrapAround` write
   `if __annotationSwapped(...)` around the levels they name, and the
   choice is a context key of the prelude (`__annotationSwaps`). Test:
   the projects of `tests/swaps/`, run by `selfhost_test`.
   Annotations in the editor: the checker keeps where each name is written
   and what it means (`Hir.annotation_names` / `Program.annotationNames`,
   filled by `named_at` / `namedAt`); a new place that reads an
   annotation's name must call it.
   generated nested types and package declarations are source text made
   before collection (`declared.rs` / `hir/declared.dovy`, from the syntax
   alone through `Filler` of `quote`), appended after the file as `web`
   and `diff` do. Reflection reaches extensions and methods of generic
   types; a call with concrete type arguments does not make its caller
   reflective.
   "Late" members (26 Dec: reflective defaults of traits, methods that
   implement a trait's or that a subclass may replace, a type's own
   `show`): the call keeps the member, and once every body is checked
   `check/late.rs` / `check/late.dovy` walk the program's instances as
   lowering will and make an expansion per type (`Hir::late`,
   `Checker.lateMade`), which lowering, the compile-time interpreter,
   effects and init cycles look up. Whatever finds a function to run must
   ask there (`expanded` in `lower.rs`, `expansionOf` in dovyc). They see
   the members visible where they are written. A reflective default on an
   open class has a slot per class (`inherit::late_slots`,
   `check/lines.dovy`). `break` in `comptime for` unrolls it inside two
   loops marked `unrolled`. A default argument that itself reflects
   (`n: String = T.name`) is still an ordinary error.
   Run-time reflection (26 Dec, `@Derive(Reflect)`): all of it is Dovy in
   `crates/dovy_hir/src/reflection.dovy`, a fifth file of the prelude, on
   compile-time reflection. The compilers only add `Reflectable` to marked
   types and the classes below them (`derive::reflectable`,
   `members.dovy`), and let the prelude's functions named `__reflect...`
   see what the author chose (`at_run_time`, `reach_of`; `atRunTime`,
   `reachOf`). Write `Dynamic` there, never `dyn`: a `dyn` type anywhere
   turns on `__dynCall` for every program. An error inside the prelude's
   expansion is reported at the call (`Expansion::refused`).
   A dev build of `dovy` verifies the MIR of all it lowers: checking or
   building `compiler/` takes minutes unless `DOVY_VERIFY_MIR=0`.
   Since 21 Dec:
   the reflection of 13.5 left undone (`T.methods`, `T.constructor`,
   `T.traits`, `T.supertype`, `x.set`, `x.call`; Rust `Meta::{Trait,
   Method, Param}` in `check/reflect.rs`, dovyc `META_TRAIT/METHOD/PARAM`
   in `check/reflect.dovy`). `apply(target: TypeDecl)` is `Act::Check` in
   `wrap.rs` (`isCheck` in `wrap.dovy`): the block becomes a reflective
   template `__dovy_check{n}<target>`, expanded per type by a generated
   `__dovy_checked{n}_{adt}`; inside it `if`/`for` go comptime
   (`in_check`), parameters read the use's argument thunks (`check_args`),
   and `error`/`warning` report at the declaration (`decl_diagnostic`).
   `quote { }` is the syntax kind QUOTE_EXPR (tokens kept verbatim); the
   template engine is `crates/dovy_hir/src/quote.rs` /
   `compiler/src/hir/quote.dovy`, run from `generate` before each check:
   it evaluates the block's `let`s and `target.addMethod/addStaticMethod`
   calls syntactically from the declaration as written, splices, parses
   the result and calls `add_member`/`addMember`; those statements are
   blanked out of the check template (`without_generation`). Generated
   members are recorded in `hir.quoted`/`program.quoted` for
   `dovy expand FILE` (`expansion` in lib.rs / quote.dovy; compared in
   `selfhost_test`). Debugging (25 Dec): the code of a quoted member has
   the positions of the quote's lines in the annotation's file, so a
   debugger steps through them. The filler keeps, for each byte of the
   member's text, where it is written (`Val::Code(text, origin)`,
   `QVal.origin`; a splice's bytes are at its `$`, a nested quote keeps
   its own, `shift` follows a splice parsed again); `add` records it in
   `cx.quoted_at` / `c.quotedAt` (`QuotedAt`). Rust rewrites the body's
   spans with it after the check (`check.rs`, beside `generated_at`),
   dovyc reads it in the lowerer (`FnLower.writtenAt`). Errors stay at the
   annotation's use, and the member itself too (Rust: the use, dovyc: the
   type's name, as before). Code of a function in another file than the
   function gets a `DILexicalBlockFile` scope in release builds
   (`file_scope` / `fileScope`; `residue` reads it as its subprogram's).
   Tests in `debugger.rs`: `steps_through_the_lines_of_a_quote` (lldb-dap)
   and `the_code_of_a_quote_is_at_its_lines` (`mir-text`).
   Built-in annotations (26 Dec, Rust compiler only): what the compiler
   writes as Dovy text for `@Data`, `@Builder`, `@Derive` and `@Soa` is
   also kept as one file, `Hir::generated_file` (`Cx::write_generated`,
   called by `derive::add_member`/`add_property` and where `collect.rs`
   declares a builder or `@Soa` type; nothing for the prelude's types).
   `cx.gen_place` gives each such function what to add to a position of
   its code to have its place in that file, and `check.rs` moves the
   body's spans there (file number = count of files, prelude included)
   when `dovy_hir::GENERATED_FILE` is set. `check_and_lower` in the CLI
   sets it for every build but a notebook cell and the `mir`/`mir-text`
   commands (`PRINTS_MIR`: their output is compared with dovyc's and the
   file's path is the machine's), writes the text to
   `OUT/generated/NAME.generated.dovy` and adds it to the sources and to
   `Program::files`. In such a build the members start at the annotation
   (`generated_entry`, `gen_entries`), so a breakpoint on the line of
   `@Builder` or `@Data` stops in each of them. `==` and `hash` are
   `intrinsic()`: nothing to step. The editors close the generated file
   once the top frame is out of it (`leaveGeneratedCode` in the VS Code
   extension, `leaveGenerated` in `DovyDebugProcess.kt`). Tests:
   `steps_through_the_code_of_a_builder` (lldb-dap) and
   `a_build_writes_the_generated_file`. Same day, schema errors of an
   `@Query` (24.6): the language server now calls
   `schema::set_migrations` before its check (`lsp/mod.rs`, `check`), so
   an editor reports them without a build, and `repo.rs` `named_in` puts
   the error on the table or column named, inside the SQL text, instead
   of the method's name (Rust only; dovyc keeps the method's name; test in
   `db.rs`). Not done: the same in dovyc
   (`derive.dovy` could fill `c.quotedAt` with a shifted identity and the
   driver write the file), wrappers, and `dovy expand` still prints
   nothing for built-in annotations.
   Tests: `run/reflect_members`, `run/annotation_checks`,
   `run/quote_methods`, `errors/reflection_members`,
   `errors/annotation_checks`, `errors/quote_errors`.
   `assertCompiles`/`assertCompileError`/`assertCompileWarning` (40% now)
   are checker builtins (`check/compiles.rs`, `check/compiles.dovy`): the
   snippet plus every top-level declaration of the test's package (no
   tests, imports or `main`; files found through `cx.sources` and the
   applies) is checked as one program with `check_view` / `collected` +
   `Checker`, and the call becomes the prelude's
   `__compileAssertion(ok, message)`. Tested by the `compiles` project of
   `selfhost_test` (both compilers, same report).
   Aspects (13.6, Phase 7 row at 95% on 27 Dec): a use of a wrapping annotation
   (declared `on Function`, with a Wrap apply) on a class or value is
   allowed by `read_use`/`readUse`, which takes `only`/`except`/`members`
   off its arguments into `cx.type_wraps[(adt, ann)]` (`typeWraps` keyed
   "adt:ann" in dovyc); `@Unwrapped(A)` is read like `@Derive` into
   `cx.unwrapped`. `generate` adds the type's uses to each chosen method
   (`chosen_methods`) before the method's own, so they wrap outside.
   `hir.wrappers`/`program.wrappers` feed `dovy explain wrappers FILE`.
   Tests `run/type_wraps`, `errors/type_wraps`, `explain` in
   `selfhost_test`. 26 Dec: `extend` blocks, every
   function kind, composed annotations (`annotation Service = [A, B]`),
   `call.receiver`/`call.proceedWith`/`target.declaringType`, and the
   wrappers in the editor (`run/wrapping_everywhere`,
   `run/composed_annotations`, `errors/wrapping_refused`). 27 Dec: static
   functions of generic types, and routes, providers and GraphQL operations
   in a composed one (`BROUGHT`, `run/composed_routes`). Left:
   `@Repository`, `@Query` and `@Derive` there, read from the syntax.
   This lane is paused since 27 Dec, 10:20 (owner's decision); its rows left
   open: Your own annotations (88%), Aspects (95%), Fluent assertions (94%).
   Spec examples of syntax designed but not parsed yet (composed
   annotations, object expressions, `for ... where`, validation forms,
   multi-key `with`, `bench` with a parameter) are tagged
   `kotlin dovy design`: `spec_examples` checks that they still fail to
   parse, and says to change the tag once one parses (22 Dec). An example
   that parses but that the compiler refuses is tagged
   `kotlin dovy unbuilt`; whoever builds the feature makes it
   `kotlin dovy` (27 Dec, two examples of 32.2).
   Next in the row: `addNestedType` (a type must exist at declaration
   time, as `builder_decl` does, so it needs an early syntactic pass),
   `DeclVisitor`/`SyntaxVisitor` (object expressions do not parse yet),
   `emitResource`, `finish`/`after`, `assertExpands`, generated code in
   the language servers, `@Builder` on the API.

20. **Performance lane** (cloud thread, 21 Dec; owner's ask: Dovy-AI was
   slower than PyTorch, the goal is to be faster, then the rest of the
   stack). Everything measured is in [bench/PERF.md](bench/PERF.md), one
   entry per change with before/after figures and the tests run; read
   its last entries first. Tools: `bench/ai/run.py` (whole suite, rewrites
   `assets/bench/ai-*.svg`: `git checkout assets/bench` unless the charts
   are wanted), `bench/ai/matmul/run.sh` (products by shape),
   `bench/ai/memory/run.py`, PyTorch in `/opt/torchenv`, data in
   `target/ai-data`, `DOVY_THREADS=1` for one thread; the machine is a
   noisy 4-core VM, so old and new binaries are run alternately.
   On main: LayerNorm and crossEntropy in one pass; `dovy_rt_parallel`
   (spec 11.1), a loop whose indices idle carriers take with no task
   (body: a top-level `@Convention(C)` function that must not park or
   allocate; fixed-size groups so results do not depend on the carrier
   count; the pattern is `layerNormRows` in `std/ml/ml.dovy` and
   `gemmPart`/`elementPart` in `std/tensor/tensor.dovy`);
   `Simd.loadPtr`/`storePtr`/`Ptr.prefetch` (spec 10.8, both compilers);
   16-lane kernels; matrix products on pointers with packed operands,
   level with MKL per core; products, GELU, softmax and the element-wise
   helpers on the parallel loop; direct convolution (from the paused
   convolution session, whose branch is fully merged); freed blocks of
   64 KiB to 2 MiB kept by the allocator (`pool.rs`, 8 MiB at most:
   larger budgets raise peak memory); `json.decode` straight into the
   type with conformance `json_typed` comparing it with the tree reader;
   `ConcurrentMap` on flat bins. Result on 21 Dec, 4 threads, ms, Dovy
   against PyTorch: perceptron step 1.30 / 1.41, classifier step 2.9 /
   4.6, transformer step 8.6 / 9.1 (the baseline was 2.44, 8.39, 26.2);
   peak memory 60 / 157 / 43 MB against 785 / 789 / 798 (5 to 18 times
   less, 12 on average; "28x" came from one run that does not
   reproduce, see PERF.md).
   Later the same day: library packages lowered on demand (builds of
   ML programs twice as fast); `Simd` members always inlined; inference
   kernels; fills, sums and `accumulate` on the parallel loop; the
   allocator's kept blocks follow the program's peak (`kept_most` in
   `pool.rs`); loop pullbacks start adjoints at their first
   contribution and keep shapes instead of values, list gradients start
   as `zerosView()` (both compilers, `diff.rs` and
   `compiler/src/hir/diff.dovy`). Now: transformer step 7.5 / 9.1,
   perceptron step 1.05 / 1.41, classifier step 2.4 / 4.6.
   `bench/ai/large` is the public larger transformer through autodiff
   (width 512, 4 blocks, 256 tokens, batch 8; its release build takes
   1 min 40 s, 13 minutes before the loop pullbacks): Dovy 0.52-0.59 s
   a step and 887 MB, against PyTorch 0.52-0.55 s and 1.5 GB (1.15 s
   in the morning). Broadcast `x op y`, `x op scalar`, Adam's loops,
   axis sums and copies of views are on the parallel loop
   (`spreadInto`, `runsInto`, `gatherPart` in `tensor.dovy`); adjoints
   first written in a branch start as `zerosView()`; `softmax(-1)` goes
   back through `softmaxBackward`; the worker count is read once
   (`threads_wanted`), which made one example as fast on four threads
   as on one. Evening figures, Dovy / PyTorch, ms: perceptron step 0.9
   / 1.41, batch 2.4 / 2.87, one 0.0204 / 0.023; classifier step 2.5 /
   4.64; transformer step 7.5 / 9.14, one 0.39 / 0.455.
   Full suite on main that evening: 543 of 544 conformance programs
   (`tls.dovy` is a timing race under load, not from this lane),
   self-host all passing once the `quote_methods` listing was fixed.
   Left, by size of the measured gap: batch inference of the small
   transformer (3.3-4.4 against 2.8 ms: per-core GELU and softmax, and
   the head split/merge copies below the 64 Ki threshold); on the large
   benchmark products are 61% (packing 9%) and equal-shape `x op y` of
   the generated adjoints 8.6% (a LayerNorm written from operations has
   no fused adjoint); callee pullbacks compute gradients `wrt` excludes
   (design in PERF.md, last entries: variants written on demand in both
   compilers; stake 1 to 2% and 68 MB on the large benchmark);
   `Set` (1.96x its C reference) and
   `List` (1.20x); then compiler speed, Dovy-UI, Dovy-Stream, HTTP,
   none measured by this lane yet; the charts and
   `bench/results` of the AI suite, the README and roadmap figures still
   show 20 December. JSON does not read a `u64`. Old branches
   `claude/peaceful-lovelace-nbwtw0-layernorm`, `-json`, `-cmap` on
   origin are merged in substance and can be deleted.

   **State 21 Dec 23:45 UTC (resumed after a pause).** On main: the
   `tls.dovy` race fixed; `GroupNorm`/`SiLU` in one pass; called functions
   skip the gradients `wrt` excludes (same-file callees; imports need the
   import mapping to know `__vjp_<n>` names); GELU/erf lane loops inlined;
   GRU and LSTM with one input product per sequence; `subtractedFrom`,
   `dividing`, `concatenated` in vectors; the roadmap's PyTorch figures.
   Full dev conformance on main at 3d3007a5: 546 programs, all passed.
   New benchmarks: `bench/ai/image` (conv encoder/decoder), `bench/ai/seq`
   (`seq`, and `seq_train` from the lane porting a multi-task model). That
   lane's "4 to 5 times slower" was an old compiler without `--cpu native`;
   measured again on main its updates take 6.33 s against PyTorch's 7.63 s
   and 14.76 s against 14.60 s, half the memory. What is still behind
   PyTorch: the small decoder at four threads (1.3 to 1.6 times: carriers
   parking between many short parallel loops, passes around the products;
   the product kernel itself is at parity on one thread), convolution
   models (`image`: 1.4 times on one thread; strided and transposed
   convolutions go through unfold/fold), batch inference of the small
   transformer. In progress in the cloud container (local branches, lost
   with it unless merged): `perf-inf` in `/home/user/dovy-ops` (bias inside
   the product, attention heads without the copy, fewer parallel loops)
   and `perf-conv` in `/home/user/dovy-merge` (strided and transposed
   convolutions on the direct path). Not done: the self-host tests and the
   release conformance suite in full after today's changes; the published
   tables and charts (`bench/results`, README) still show 20 December.

   **State 22 Dec 05:00 UTC.** `perf-inf` and `perf-conv` are merged. Since
   then on main: the allocator returns large blocks without page faults
   (`sys::tune_allocator`), the last panel of a product in narrower
   registers, carriers that stay awake between parallel loops, softmax by
   rows, stride-1 weight gradients in bands; then an `if` decided when an
   instance is lowered (release builds of ML programs: 38 s to 23 s, half
   the binary), and the allocator settings redone after they cost general
   programs memory: mappings from 1 MiB, freed ones kept by size within
   the peak (sizes a loop takes again are bounded apart, or batch
   inference refaults every layer), growing ones lengthened by `mremap`
   (`pool.rs`, `HUGE_FROM`;
   check `bench/manifest.toml` programs' peak against a run with
   `GLIBC_TUNABLES` set before changing it again). Quiet-machine tables are the dated files in
   `bench/results/2026-12-22-*`, made by the lane's one worker (a
   child cloud session), which is now on the compiler's SIMD lowering
   (`Simd.shuffle` with constant indices, `Mask.select`). The port's model:
   5.45 s and 10.54 s an update against PyTorch's 7.63 s and 14.60 s, half
   the memory. Still behind PyTorch: the larger transformer (1.12 times;
   products with `k` of 2048, packing a transposed `a`, batches of small
   products) and the small decoder on one thread (about 1.1 times). Every
   entry, kept or not, is in `bench/PERF.md`. Not rerun since: the release
   conformance suite in full (tried twice on 22 Dec and given up: the
   `ml_` and `cluster_` programs take two to three minutes each in a
   release build, hours in all; run it in shards on a quiet machine with
   `DOVY_CONFORMANCE_SHARD=i/n`); README tables. The self-host test takes
   28 minutes here; `selfhost_lower` one. `selfhost_mir` fails on main at
   `gpu_kernels.dovy` (the GPU lane's: `saxpy` is refused as a kernel
   under `DOVY_MIR_RAW=1`), so the programs after it are not compared;
   `selfhost_lower` fails on the same program (12 functions differ), and
   `selfhost`'s compile-time comparison fails on `inout_places.dovy`
   since 7ca0120a (the Dovy evaluator answers "unported (an element
   passed `inout`)"); `dovy_mir`'s `every_conformance_program_is_proven`
   stops at `cpp_import`. None are this lane's; whoever owns each should
   fix it, they hide later programs from the checks.

   **22 Dec 12:30 UTC.** Failure handlers are a chain in both compilers
   (`lower/unwind.rs`, `compiler/src/lower/function.dovy`): they were one
   written-out handler per set of owned values, quadratic in a function's
   length, and LLVM's back end is worse than linear in function size
   (`ml_functional.dovy` in release: 9 min 42 s to 24 s). If a release
   build is slow again, keep the IR (`DOVY_KEEP_LLVM=1`), count lines per
   function and calls to `dovy.rc.release` in the largest.

   **22 Dec 21:00 UTC.** The release conformance suite passed in full, in
   three shards of 25 to 31 minutes (at a741a30b; run subsets with
   `DOVY_CONFORMANCE_ONLY` after std changes). `selfhost_lower` passes 4
   of 4; `selfhost` still fails on `inout_places.dovy` (another lane's).
   On main since noon, all in `bench/PERF.md`: products of every size
   from 2048 multiply-adds on the tiles (`PACK_WORK`); a batch of a few
   rows through a wide layer (`fewRows` for 4 rows or fewer, `dot2x4`
   for transposed weights, columns shared out); broadcasting over three
   axes through tables; `stft` of any length (direct transform in bands:
   100 times faster at `nFft` 400); `DOVY_KEEP_PERCENT` (memory the
   allocator keeps, default 213, documented in docs/18-performance.md);
   small `f32` operations at addresses (2 to 4 times less per call);
   `gruGates`/`lstmGates` and their ways back in `std/tensor` (a
   recurrent step in two results where it made forty; same bits);
   `DOVY_TENSOR_PROFILE=1` (the worker's: a table of tensor operations by
   shape at exit, the first tool to reach for). PyTorch cannot be
   installed in a fresh container here (its index is blocked): NumPy on
   OpenBLAS in a scratch directory is the yardstick for products. The
   port's model, by its lane at width 64: still 3 to 3.7 times PyTorch's
   time on its text tasks before the few-row kernels (its products have
   2 rows; they should be measured again at 3694b8d7 or later), level on
   its speech task after the port's own fixes. Left, by measured size:
   a training step of a recurrent layer is bound by memory its steps
   keep for the way back (25 MB a step through the second cache);
   `tanh` (22 ns for 16 lanes, a division in it); weight gradients
   `a.t @ b` at half the forward's speed and `accumulate` of a
   transposed gradient (the worker has both); the port's peak memory
   (1.4 to 1.5 times up with the kept blocks: try `DOVY_KEEP_PERCENT`
   150 and 125 there before changing the default); `size.rs`
   `unreached_runtime_components_are_left_out` fails on main since
   before 23e4f68b (not this lane's).
   **22 Dec 23:30 UTC** (main 4b790f2e3). Added since 21:00: small
   products and dot products of f32 at addresses (`smallProductAt`,
   `dots32`); `Tensor.accumulateProduct` / `Parameter.accumulateProduct`
   (a weight's gradient summed in place; `Linear`, `GRU`, `LSTM` use
   it); no poll at the entry of an `@Inline` function (opt.rs
   `inlined_polls`, opt.dovy `inlinedPolls`); two declarations of one C
   symbol with different types get two thunks (the macOS dashboard
   build failed on `ffi$$dlsym`; fixed on Linux, not rebuilt on a Mac).
   `DOVY_KEEP_PERCENT` stays 213: 100 costs up to 12% of a step here.
   Open: the port lane's re-timing at this main and its memory runs
   (large pages off, heap for blocks under 32 MiB); stacks of tiny
   products still 1.2 to 1.8x OpenBLAS; `a.t @ b` packing with the
   worker (still 1.3 to 1.6x PyTorch on narrow gradients, worker's
   own PyTorch timings). The `interp` test runs 446 programs (floor
   78); its `script_*` programs need `dovy` on PATH. The macOS
   dashboard build is confirmed by the owner.

21. **5.5 Dovy-UI, Android** (cloud thread, 22 Dec; `ui/shell-android`,
   `editors/gradle-android`, `ui/examples/hello-android`). Mobile row 80%.
   Done: targets `android-arm64`/`android-x64` in both compilers
   (crates/dovy_cli targets.rs + toolchain.rs, compiler/src/driver
   toolchain.dovy; NDK found via DOVY_ANDROID_NDK, ANDROID_NDK_HOME,
   ANDROID_NDK_ROOT, the SDK's ndk/; API 26, `-z max-page-size=16384`,
   `-ldl -lm -llog`); `os == "android"` in @When (both compilers, the
   conditional_compilation .err lists it); the runtime builds for Bionic
   (`__errno`, Linux constants under `any(linux, android)`; valgrind,
   the fault handler and the TLS pool slot stay linux-only, and the LLVM
   pool slot is off for Android in both codegens). A dovy that carries the
   runtimes: `DOVY_RUNTIME_TARGETS=aarch64-linux-android,x86_64-linux-android`
   (rustup targets of those names). Release builds carry them (22 Dec:
   release.yml's Build step sets that variable and adds the rustup
   targets on every runner, and the smoke test fails if `dovy targets`
   says an Android runtime is not carried; +11 MB uncompressed).
   SHELL DESIGN: a Dovy function C calls runs on a Dovy pool thread while
   the caller waits, so a JNIEnv must never be used from Dovy (it crashed
   HotSpot in GetDirectBufferAddress). `jni/dovyjni.c` holds the
   Java_cc_dovy_ui_DovyNative_* natives, makes every JNI call on the Java
   thread (direct buffer, ANativeWindow_fromSurface), dlopens the app's
   library and calls `dovy_shell_*` (src/jni.dovy) with plain numbers and
   pointers; it is built by the same NDK clang into libdovyjni.so (apk.sh,
   the Gradle plugin; host-check.sh with cc). Java: DovyActivity
   (meta-data cc.dovy.ui.lib, intent extra `dovy.env`), DovyView
   (SurfaceView, Choreographer beats, insets, InputConnection,
   AccessibilityNodeProvider). Notes go to the Dovy loop through the
   `inbox` channel; Java reads published state from the `Mirror` shared
   class (beat flags). The app exports `dovy_android_main`, run on a Java
   thread "dovy-main". exitNow closes fds 1/2 and waits 300 ms so the log
   pipe drains.
   SHARED RENDERER CHANGE: ui/vulkan only: `vkCreateAndroidSurfaceKHR`,
   VK_KHR_android_surface in the instance extensions, and
   `Swapchain.android(...)` with `upright` (identity preTransform when
   supported). Nothing in ui/core gpuframe, GpuBackend or the instance
   layout changed.
   TESTS (all pass in the container): `dovy test` in ui/shell-android (14);
   `ui/shell-android/host-check.sh [dovy]` (JVM + glue + stand-in
   libandroid: tap, IME compose/commit/delete, TalkBack nodes and click,
   keys, surface lost and given, CPU fallback note, then the example's own
   DOVY_UI_TEST=1 check to "passed"); `gradle test` in
   editors/gradle-android (TestKit, offline, Gradle 8.14 in /opt);
   `cargo test -p dovy_cli --test android` (NDK builds skip with a reason).
   RUN ON THE EMULATOR (27 Dec, on the Mac: NDK 28.2, AVD Small_Tablet,
   arm64, Android 15): `apk.sh -a arm64-v8a`, then `emulator-check.sh`,
   passes on the CPU and on Vulkan, also with DOVY_UI_INSTRUMENT=1. Start
   it with `-gpu swiftshader -no-window -read-only -no-snapshot` to leave
   the GPU and the image alone. On arm64 `malloc`'s addresses carry a tag
   in the top byte: `address` is negative, so convert with `u64.wrapping`,
   and the runtime's pool takes chunks from `mmap` (`alloc_aligned`).
   LEFT: a run on a phone, and x64 on an emulator. In the cloud the
   NDK and SDK come from dl.google.com, which the Default cloud
   environment's proxy refuses (maven.google.com, Maven Central work);
   moving to the "dovy" environment and adding dl.google.com was asked and
   left unanswered: left for the owner. No /dev/kvm here, so an emulator
   needs another machine. With an SDK: `ui/shell-android/apk.sh` then
   `emulator-check.sh`; the Gradle sample is
   ui/examples/hello-android/android (AGP 8.13, untried). KOTLIN
   INTERFACE (done 22 Dec): editors/gradle-android KotlinInterface.java
   parses dovy's C header (target/<t>/<profile>/include/<name>.h), task
   dovyKotlin writes build/dovy/kotlin/<pkg>/<Object>.kt, and each
   dovyBuild<Abi> compiles the JNI glue into lib<name>_kt.so linked with
   -l<name>. KotlinInterfaceTest compiles the Kotlin with
   kotlin-compiler-embeddable and calls a host-built Dovy library when
   DOVY names a dovy (`DOVY=$PWD/target/release/dovy gradle test`).
   AAB AND PLAY SIGNING (done 22 Dec): the plugin builds per build type
   (dovyBuild<Type><Abi>, build/dovy/<type>/jniLibs into
   sourceSets.<type>, hooked on pre<Type>Build; debug dev, others
   --release; `release = true` forces it); AGP's bundleRelease and its
   signingConfig do the rest (sample: -PdovyUploadStore=...). apk.sh -b
   (BUNDLETOOL jar) -k keystore (DOVY_ANDROID_KEY_ALIAS,
   DOVY_ANDROID_STORE_PASS, DOVY_ANDROID_KEY_PASS); aab-check.py checks
   layout, ELF machine, 16 KiB p_align, APK zip alignment, signature
   (hostcheck/test_aab_check.py, 6 tests). bundletool and aapt2 come from
   dl.google.com too (maven.google.com redirects there), so apk.sh -b is
   untried here.
   INSTRUMENTED-TEST HARNESS (22 Dec): `cc.dovy.ui.DovyInstrumentation`
   (plain android.app.Instrumentation: androidx.test comes from Google's
   Maven, whose downloads redirect to the blocked dl.google.com) in every
   app's manifest (`<instrumentation>`, targetPackage set by apk.sh, or
   `${applicationId}` in the Gradle sample; the plugin copies the class).
   `am instrument -w [-e renderer cpu] [-e timeout N] <pkg>/cc.dovy.ui.DovyInstrumentation`
   starts DovyActivity with DOVY_UI_TEST=1, sends the app home and back on
   "waiting for the background", and finishes on "passed"/"failed" (result
   key `dovy-ui-test`; RESULT_OK only when passed). It reads the lines
   through `DovyActivity.lineListener`, called by the log copier, because
   the check's exitNow ends the process 300 ms after its verdict.
   `DOVY_UI_INSTRUMENT=1 emulator-check.sh` uses it. Never run (no device
   here). `java-check.sh [android.jar]` compiles all the shell's Java
   against android.jar, or against Robolectric's android-all 16 from Maven
   Central (200 MB, cached in ~/.cache/dovy, SHA-1 checked; it includes
   hidden APIs); test `the_android_shell_compiles_against_the_framework`
   (skips unless DOVY_ANDROID_JAR or the cached jar). Emulator: still
   impossible here (no /dev/kvm; the emulator and system images come from
   dl.google.com).
   PUBLIC API, LIFECYCLE, IME (22 Dec, mobile row 88%):
   `public-api-check.sh [classes-dir]` runs PublicApiCheck.java (its own
   class-file reader): every android/dalvik/java reference of the shell's
   classes must be in the public stubs `com.google.android:android:4.1.1.4`
   (API 16, Maven Central, cached, SHA-1 checked; supertypes walked) or in
   `api-since-17.txt` (the later API the shell calls, each with its level,
   verified to exist in android-all 16); @SystemApi/@TestApi members,
   com.android.internal and framework class names in strings are refused;
   test `the_android_shell_uses_public_api_only` (a class using
   ActivityThread fails). Add to api-since-17.txt when the shell calls
   newer API; min SDK 26 means levels above 26 need an SDK_INT check.
   Lifecycle: the library runs between onStart and onStop (resume+beats,
   beats off+pause), onWindowFocusChanged brings the keyboard back,
   onDestroy releases the a11y listener, onLowMemory trims;
   DovyNative.load(lib). IME: commitText's newCursorPosition,
   deleteSurroundingTextInCodePoints, getCursorCapsMode, context menu
   (select all, cut, copy, paste through ClipboardManager), extracted-text
   monitoring (token, updateExtractedText), initialCapsMode.
   ROBOLECTRIC (`gradle -p ui/shell-android/robolectric test`, 11 tests,
   test `the_android_shell_runs_under_robolectric`): Robolectric 4.18.1
   from Maven Central (repo1.maven.org: plain mavenCentral() redirects
   big jars to gcp.mirrors.maven.org, refused here). androidx.test is
   Google-Maven-only, so androidx-test/ holds a 14-class stand-in of the
   monitor Robolectric calls; nativeruntime-dist-compat is excluded
   (legacy graphics/SQLite modes); android-all is also testRuntimeOnly
   (JUnit reads @Config outside the sandbox). The Choreographer is paused
   with a 16 ms frame delay, else DovyView's self-posting frames keep
   ActivityController.setup() idling forever. fake/ replaces DovyNative.
   HOST CHECK UNDER LOAD (fixed 22 Dec): the library takes one beat at a
   time and drops the beats sent meanwhile, so when a frame took more than
   16 ms HostCheck's fixed `beats(5)` read before the tap was handled (it
   failed every time with 8 busy loops on 4 cores). `DovyNative.idle(ms)`
   (dovy_shell_idle, Note.Idle through `ask`) waits until the loop handled
   everything posted before; HostCheck's beats wait for it after each beat
   (retrying while the loop has not started). Passes 3/3 under that load.
   Also left: the iOS toolchain in the Dovy compiler (it never got one
   either).
   FOUND ON MAIN (22 Dec, not this lane's): `cargo test -p dovy_hir --test
   incremental` fails on main too (`DOVY_INCR_PROGRAM=inject_profiles`,
   seed 7): after an edit renames `Failure` to `xFailure` in a return
   type, the incremental check keeps `Report`/`Job` typed and misses the
   two "`?` needs a value that may be null or a `Result`" errors the
   check from scratch reports. Owner of the incremental checker: fix there.

22. **Dovy-3D, a 3D library** (cloud thread, 22 Dec, branch
   `claude/pensive-gates-xgo5zm`; `3d/`, roadmap row 7.7, 1 new unit in
   Phase 7). Its own dependency, not std: `3d` is the package `dovy3d`
   (no dependencies), `3d/ui` is `dovy3dui` (`Viewport3D`, depends on
   `dovy3d` and `ui`, dev-dependency `uivulkan`), `3d/examples/viewer` a
   model viewer (`dovy run -p viewer -- FILE`). Workspace group `3d`;
   module `3d` may depend on `ui` (MODULE_DEPENDENCIES in build.rs, docs/03);
   `cargo test -p dovy_cli --test build the_3d_packages` runs both suites.
   Done: Mesh (colours, normals, uvs, materials, faceMaterials), Vec/Quat/
   Mat4 (column-major)/Transform, Box3, Ritter sphere, centred/normalised,
   normals, welded, simplify (vertex clustering, bisection on the grid);
   PLY ascii/LE/BE read any layout, written in trimesh's layout; OBJ+MTL;
   glTF/GLB (nodes, strips, fans, all accessor types, shared attributes
   reused across primitives); STL; `load`/`save` by extension; CPU
   rasterizer (`render`: near clipping, canonical-order edge functions so
   shared edges have no cracks, depth buffer, Lambert and GGX PBR in linear
   light, wireframe, points, supersampling); `project` (per-face shaded
   triangles far to near, for vector/GPU renderers); `expectGolden`.
   Dovy-UI gained, for the viewport and for anyone: `Modifier.onPointer`
   (captured until release, local coordinates), `onWheel`, `onKey` (before
   shortcuts), the `Canvas` component (`CanvasArea(bounds, scale, gpu)`),
   and `Window.gpuDrawn`, set by `drawFrame` (Vulkan, D3D12) and the Metal
   renderer's `present`; changing it forces a repaint. Tests: `3d` 39,
   `3d/ui` 10 (goldens viewport-cpu/gpu, Vulkan on lavapipe vs the
   reference rasterizer), ui/core 210. Files written by trimesh 5.2.6 are
   in `3d/testdata`; Dovy's files were read back by trimesh (checked by
   hand from a scratch venv, not in the suite). Viewer run under Xvfb with
   `DOVY_UI_RENDERER=vulkan` (GPU path) and without (CPU); needs
   libx11/libxi/libxtst/libxkbcommon/libwayland/libdbus dev packages to link.
   GPU DEPTH (item 1 of the lane's second list, done): `Op.Scene(r,
   Scene3D)` in ui/core (`scene.dovy`: SceneMesh/SceneLight/Scene3D, the
   reference rasterizer `sceneImage`, drawn at `samples` 1 or 2 per pixel
   side with its own depth buffer, opaque meshes then translucent ones
   without depth writes; lines become screen-space quads in
   `SceneMesh.gpuVertices` so both renderers draw them alike). ui/vulkan
   `scene.dovy` + `shaders/scene.vert|frag` (built by `shaders/build.sh`,
   glslang-tools from apt): per scene the main pass is ended, the scene is
   drawn in its own pass (RGBA8 + D32_SFLOAT, cleared) at 2x and blitted
   (linear) into its box clipped to the batch, then the main pass resumes
   with LOAD. Records in a per-frame storage buffer (96 floats a scene: proj,
   8 lights, params; 64 a mesh), two push constants; vertex/index buffers
   cached per `SceneMesh.key`+colour, dropped 3 frames after last use;
   mesh textures go into the pictures texture (texelFetch bilinear,
   repeat). Front face is COUNTER_CLOCKWISE (the VS flips y, so the image
   is not mirrored). Vulkan matches the reference within 1 level on lavapipe.
   `DOVY_UI_GPU_SCENES=0` falls back to pictures. ui/metal, d3d12 and web
   draw `sceneImage` as a picture (GpuFrame.canDrawScenes false): a Metal
   scene pipeline is for the Mac lane. Viewport3D emits Op.Scene on GPU
   windows (points still painter-sorted squares).
   TEXTURES (item 2, done): `Material.baseColorTexture: Texture(name,
   image?)` (std `image.Image`), `textures.dovy` (withTextureFiles: unique
   `.png` names the writers use; resolveTextures beside the file;
   writeTextures). Mesh.uvs origin bottom-left (OBJ/PLY/trimesh); glTF
   flips v on read/write; shapes' uvs changed to match. OBJ `map_Kd`
   (Kd set to white), PLY `comment TextureFile` (trimesh), glTF images
   embedded as PNG in the buffer (both .glb and .gltf). CPU raster samples
   bilinear/repeat perspective-correct; viewport passes uvs (flipped to
   top-left) and the image to SceneMesh. Checked with trimesh both ways
   (scratch venv, not in the suite).
   LIGHTS (item 3, done): point lights (Light.position/range,
   `Light.point`; glTF punctual falloff) and IBL: dovy3d
   `environment.dovy` `Environment.of(equirect)` = SH9 irradiance (times
   band convolution) + 6 prefiltered levels 64x32 stacked (sRGB RGBA8);
   split-sum with Karis's EnvBRDFApprox; replaces `ambient` when set.
   Same maths in dovy3d raster (`Lighting` value), ui/core scene.dovy
   (`SceneEnvironment`, SceneLight.position/range) and scene.frag; scene
   records are 160 floats (88 env params, 96 rotation, 112 irradiance),
   env levels placed in the pictures texture. GPU limit 8 lights.
   Left: the viewport on a Mac (Metal) and Windows.
   METAL / D3D12 SCENE PIPELINE (not started: needs a Mac, then a Windows
   machine; no machine was attached to the cloud session, and an untested
   GPU pipeline was not put on main). Today both draw `sceneImage(...)`
   as a picture (GpuFrame.canDrawScenes false), which is correct but CPU
   bound. Plan, mirroring ui/vulkan/src/scene.dovy: port
   shaders/scene.vert|frag to MSL (then HLSL) unchanged in maths; same
   per-frame records (scene 160 floats, mesh 64; float 48 of a mesh =
   the environment background triangle); vertex buffers cached by
   `buffersKey`; an offscreen RGBA8 + Depth32Float target at 2x, opaque
   pipeline (depth write, LESS_EQUAL) then translucent (no write), CCW
   front faces, no culling (fragment discards back faces when asked);
   blit linear into box ∩ clip, then resume the main pass. Test as
   ui/vulkan/src/scene_test.dovy does: the crossing scene, textures and
   environment against `Image.drawing` (<=0.1% channels off by >3),
   then set canDrawScenes true for that back end.
   BACKGROUND (done): `RenderOptions.showEnvironment` /
   `Scene3D.showEnvironment` draw the environment's level 0 where nothing
   is covered. Vulkan draws it as a fullscreen triangle first
   (`BACKGROUND` SceneMesh, mesh record float 48 = 1, depth 1.0, view
   direction from the projection's p0/p5/p8/p9); Metal/D3D12 get it
   through `sceneImage`.
   SCENES (item 4, done): dovy3d `scene.dovy` (Scene, Node, Instance,
   Animation, Channel with Linear/Step/CubicSpline; `at(i, t, looping)`
   poses). gltf.dovy writer is now `GltfWriter` (meshes, nodes,
   animations into one document); `decode/encodeGl(b|tf)Scene`,
   `loadScene`/`saveScene` (non-glTF flattened). dovy3dui
   `SceneViewport3D`: per-mesh scene meshes cached by key
   (`graphParts`), one copy per instance with its own modelView, so
   Vulkan shares buffers. Playback: ui/core `frameClock(running)`
   (animate.dovy; a FrameClock slot, adds the component to `animating`
   while running so `moving` keeps shells drawing); the viewer's
   `Player` poses the scene with it (Play switch). trimesh interop checked both ways (scratch).
   PICKING (item 5, done): dovy3d `pick.dovy` (Ray.through via inverse
   projection*view, slab box test, sphere, Möller-Trumbore; Bvh: midpoint
   split on longest centroid axis, 4 faces a leaf, flat arrays, depth
   first; ScenePicker with `posed`). Viewports: `onPick` on tap (moves
   under PICK_SLOP_DP); size comes from the last draw (cache.width/
   height), so tests draw a frame (`screen.image()`) before tapping.
   REGISTRY (item 6): `dovy3d` 0.1.0 is PUBLISHED (22 Dec, done from the
   owner's Mac with his approval): tag `3d/v0.1.0` at c76f0fb2,
   dovy-index commit 22109cc, `tools/index.py check` ok; from empty
   projects `dovy search mesh`, `dovy add dovy3d`, build and run work
   (checked on the Mac and in a cloud container). For the next version:
   bump `3d/dovy.toml`, merge, then from a clone on main `git tag
   3d/vX.Y.Z && git push origin 3d/vX.Y.Z`, `cd 3d && dovy publish
   --index <clone of dovy-index>`, `python3 tools/index.py check`, commit
   and push the index (tag and index pushes need the owner's yes).
   `dovy3dui` cannot be published while it has `path` dependencies
   (dovy3d, ui), as ui/vulkan and the other ui sub-packages: once
   dovy3d and ui are on the registry, switch them to `version`
   dependencies and publish it the same way (tag `3d/ui/v0.1.0`).

23. **Dovy-DB: full-text search and a GIS** (session on the owner's Mac,
   24 Dec, branch `claude/dovydb-search-37620a`; roadmap 5.1's last row).
   Done: `db/search` (`dovydb_search`), `db/hybrid` (`dovydb_hybrid`),
   the geometry half of `db/geo` (geometry, formats, earth, grid, gis),
   and the point where models extend SQL, `SqlExtension` in
   `db/core/src/extension.dovy`, used by `db/sql/src/extend.dovy`: type
   names, overloaded functions and operators, index methods. The `dovy-db`
   server links all three (`{ [TextSearch(), Hybrid(), Gis()] }`).
   Guides: db/docs/full-text-search.md and geospatial.md, with what is
   left out. Benchmark: bench/search (its README has the numbers).
   Things that cost time to learn:
   - Values of extension types are text in PostgreSQL's written form on
     the wire and in SQL. A `tsvector` is stored packed (`Datum.P`, row tag
     6, `db/core/src/packed.dovy`): `Table.get`, `scan` and `getAll` give
     it as text unless asked with `packed = true`, so a reader that knows
     nothing of it is right by default. `evalPacked` keeps it packed on
     its way to an extension's function or to storage. Vectors stored as
     text by earlier versions are still read; an earlier version cannot
     read tag 6. Geometries are still EWKB hex.
   - Packing alone took a long question's `ts_rank` from 0.86 s to about
     0.35 s: what was left was reading the matched rows' blocks. So the
     `gin` index keeps weights and `SqlIndexMethod.leading` ranks from the
     postings (`db/search/src/rank.dovy`), and only the first rows are
     read. A `gin` index made before lacks the option `weights` and ranks
     from the rows until it is created again. The sums are made in the
     same order both ways: a rank is the same to the last digit.
     Measured on 57,638 posts: 6.4 ms against PostgreSQL's 22 ms (875 ms
     before, 4.2 ms after, old and new servers in turn). Loading did not
     change and is the weak point: 5 times PostgreSQL's time.
   - Failing with and without that change on the owner's Mac on 24 Dec:
     four tests of `db/cluster` (snapshot catch-up, growing 3 to 6 nodes,
     repeated partitions, the hot pair) and, most times, `db/replicate`'s
     "rows that fail are quarantined" (`rejects` still 0 when read).
   - `Kv.kvRunThere(task, spans, inputs)` runs a registered task
     (`spanTasks.add`) on the node that leads each span; a program that
     serves a cluster calls `serveSearch()` before joining. Null means
     "read it here" (span over several ranges, own writes, old node).
   - `search_match` is answered by its index alone (`indexOnly`): update,
     delete and `for update` keep the answer instead of asking again on
     the locked row, unless the row changed.
   - The answers were compared with PostgreSQL 17.11 (1,692 statements)
     and PostGIS 3.4.3 (5,910) with `db/compare` (its README has the
     commands; same result again on `main` on 25 Dec). Run it after a change
     to `db/search` or `db/geo`; the pairs worth keeping are in `sql_test.dovy` and `gis_test.dovy`.
   - Seen on the way, not this lane's: `DOVY_SELFHOST_ALL=1` on
     `selfhost_lower` differs on `db/bench` alone, in `Simd.loadPtr` (the
     compiler written in Dovy lists two locals in another order); not
     investigated.
   - The three segfaults of `dovydb_cluster_test` on 24 Dec, in
     `dovy_runtime::pool::alloc` under `std.cluster`, fixed the same day.
     They were a runtime bug on `main`, nothing of the cluster or of the
     jobs lane (one report is from that lane's build of `main` as it was
     before its work). `destroy_one` (dovy_runtime lib.rs) looked the
     carrier's block pool up, ran the block's `close` and `drop`, then
     freed the block into that pool. The pool was looked up again after
     `close`, not after `drop`; but the `drop` of a `Task` waits for its
     fiber, so the fiber may park there and go on on another carrier. Two
     threads then changed one free list, a block was handed out twice, and
     a list head read as a live object's count (1, 2, or 1 with the
     `ATOMIC` bit) was the crash. `TaskScope.spawn` lets go of tasks that
     are just ending, so a busy cluster did this all the time. Now no
     caller passes a pool: `pool::dealloc` looks it up as it frees.
     Regression: conformance `run/task_drop_moves.dovy`; its second half
     drives `TaskScope.spawn` alone and gave the reports' own stack
     (`pool::alloc + 120` under `spawn + 168` and `+ 296`). To read such a
     report: a free-list head that is a small number is a count, so
     suspect a block handed out twice before a write after free. 0.5.0
     and the releases since 7 Dec have the bug.
   - Two things seen on the way, fixed later on 24 Dec:
     - "A hot pair of rows on two ranges" committed 2 to 4 times in 3 s on
       the owner's Mac. A real livelock, not a slow build: a commit
       prepared the range of its first write first, so writers going
       ant-zoo and zoo-ant each held what the other needed, and 242 of 244
       commits were refused. Now `commit` (txn.dovy) prepares in the order
       of the range ids, the anchor being the first, and a read that meets
       an intent waits for its decision up to `SETTLE_WAIT` (0.5 s)
       instead of failing at once (`settle`, node.dovy). Twelve writers in
       each other's way now commit as often as one alone: 26 in 3 s, which
       is this Mac's limit (four log rounds of 28 ms each, nearly all
       `F_FULLFSYNC`). The test measures that speed first and gives the
       writers the time of 60 lone transactions, 3 s at least; the bound of
       20 is unchanged. Losers still give up after 20 attempts now and
       then: one of twelve wins each round.
     - A debug-built `dovy` refused `ShapeIndex.remove` of `db/geo`. No
       leak: the MIR verifier did not see that an aggregate retained in one
       block and copied into another (a list element into the box of a
       captured variable) hands its references over. Fixed in verify.rs
       and compiler/src/mir/prove.dovy (`give_refs`); regression:
       conformance `run/boxed_element.dovy` and a unit test in verify.rs.
   Left, in the order that seems useful: other stemmers (German, Spanish),
   overlays (`ST_Union`, `ST_Intersection`), `order by g <-> p limit k`
   from the grid, `pg_trgm`'s operators over the trigram analyzer, a
   packed geometry (as `tsvector` has), the engine round trip per row that
   an insert's unique-key check makes (`clashOf`, 9% of a load),
   PostgreSQL's own fragment choice in `ts_headline`.

### Safety, the third reason beside fast and readable (24 Dec)

Later the same day: the safety scene is in the two English videos (desktop at 0:36.8, 52.6 s; mobile at 0:10.8,
15.5 s), live on dovy.cc; `videos/narration/README.md` says how it was made. The Arabic videos and the GPU scene are
not done. The home page line is "Safe by default: ..." on its own line, naming six bug classes, because the owner
found "do not compile, or stop cleanly" read as two weaknesses only. The web host went over its space limit that day with the longer videos (about 98 MiB used; writes are then refused and an overwritten file is left empty, which blanked the home page for a few minutes), so the desktop video was re-encoded smaller (crf 25, 30 MB instead of 47 MB) and the site is at about 82 MiB. Keep it well under 95 MiB:
`deploy.sh` uploads through temporary copies and the host refused whole runs on 24 December, so a changed video has to
be uploaded in place (delete, then put), and a refused run can leave `releases/index.json` missing: check it after
every deploy.

Owner's ask: sell Dovy's safety from the home page, next to speed and
readability, with the U.S. government's concerns about C and C++ up front.
Where it lives: `site/safety.html` (hand-written, in the sitemap list of
`tutorials.rs`), `docs/29-memory-safety.md` (the full table: each bug class
with its rule and tests, what is outside, C and C++ behind `unsafe`, other
languages, the record), the home page (a fourth line of the headline, the
band `#safe` right under the hero, two cards in "Why another language?"), the README's why
list, three FAQ entries, `docs/ai/dovy-essentials.md` and the summary
sentence of `llms.txt`. Tests added for 10.7 and 10.11, which had none:
`errors/memory_safety`, `run/memory_safety`.

Rules for this message:
- Never "more secure than any other language": Rust, Swift, Java, Go and
  others are memory-safe too. The claim is the combination: memory-safe and
  free of data races by compile-time checks, at C's speed, readable. Each
  safety claim names its rule and says what is outside it (`unsafe`,
  `import c`, `import cpp`, the runtime's own Rust and C, compiler bugs).
- The record stays on the page: 0.5.0 closed holes in "a data race does not
  compile"; no third-party audit; pre-1.0. A new hole is added there with
  its test.
- Cite only documents that were read: ONCD "Back to the Building Blocks"
  (Feb 2024), CISA and FBI "Product Security Bad Practices" v2 (Jan 2025:
  the roadmap date is "by the end of 2025"; "January 1, 2026" was v1), NSA
  and CISA "Memory Safe Languages" (June 2025; its list of example
  languages is the one with Ada, Delphi and Ruby), MSRC 2019, Chromium,
  Google's Android posts. The NSA sheet of 2022 was not read and is not
  cited. media.defense.gov refuses scripted fetches; a browser reads it.
  None of these documents approves a language, and Dovy is on no list.
- Videos: the memory-safety scene and a GPU-against-PyTorch scene are
  scripted in `videos/narration/README.md` (voices in
  `scenes/make_memsafe.py`, `make_gpu.py`), not rendered: the Kokoro model,
  the plates and demucs are not in the repository. Arabic lines not written.
- The GPU scene's figures are those of `site/genta.html#benchmark` (the
  GENTA lane's, like for like, measured again on 24 December: 2.5 to 5.6
  times faster on all five tasks, peak memory 12 to 31% lower). They are in
  `site/suites/dovy-ai.json`, which every page's chart reads.

On 25 December the memory scene of the two English videos became one "AI benchmark" scene ("Why rewrite in
Dovy-AI?"): the small models on the CPU (12x less memory), then GENTA on the GPU against PyTorch (time, then peak
memory), with `dovy.cc/genta.html` on screen. `videos/narration/README.md` has the commands. Later that day both it and the math scene became a spoken
question followed by its reasons (the owner found the voice flat and the screen empty). An annotations scene followed (Lombok equivalents, `dovy expand`,
the debugger: it stops in generated code by name but cannot step through it, see the README). Desktop 10 min 38 s
(32.0 MB), mobile 4 min 36 s (29.4 MB). The Arabic videos have neither the safety scene nor this one.

### What fibers share, and 0.5.0 (23 Dec)

The holes in "a data race does not compile" are closed in both compilers:
inferred and `lazy let` fields of a `shared class`, a generic function that
hands its `T` to another fiber (`sharing.rs`, `compiler/src/check/sharing.dovy`:
each call is checked with its own `T`), and a `Channel`, `Signal` or
`Broadcast` whose items are not safe to share. A plain object bound with
`ContextKey.with` stays with the fiber that bound it (null elsewhere). A
feature the manifest does not declare is an error in `@When`, `feature()`,
`Feature.enabled` and a component's `when`. Tests: `errors/shared_inferred`,
`shared_handed`, `shared_channel`, `run/context_own_fiber`,
`run/sql_migration_text`.

Also fixed for 0.5.0: a block whose value was a number, or a value without
references, read out of a local that has some (`{ let s = Step(p, []); s.at }`)
gave zeros, in every back end and since long before 0.4.0 (`close_scope` in
`lower/rc.rs`, `closeScope` in `lower/function.dovy`;
`run/block_value_outlives_scope`). It is what made
`consensus.replicated` with a state of integers never change. A type that
takes fields from a trait or a superclass shows, compares and hashes them
and its own (`header_fields`), and `@Hidden` holds where a field is
inherited (`run/inherited_fields_shown`). `fun eq` on a value warns that `==`
does not call it. `dovy run` and `dovy test` give `DOVY_SCRIPT_WORKER`
themselves.

A Dovy library (Python, C, Go) crashed at its first call about once in 40
starts on macOS: its workers all made the thread slot of `sys.rs`
`worker_slot` at once. `init_library` now makes it first; the C library test
starts 200 processes.

`@Cached` on a function that returns a `Result` keeps only its `Ok`s, so the
sharing check looks at the `Ok` type there (`KEEPS_OK` in both `sharing`
files). A quick check that nothing valid is refused: `dovy check` on every
`tests/conformance/run/*.dovy` and every project takes 30 s on a Mac.

Known, from the books' probes: allocation asserts count the whole process
(use `@Serial`); a Java library exporting a value named `Entry` does not
compile in Java; `addNestedType` in an annotation adds nothing.
A `const` List or Map is built again at every expression that names it (bind
it once per function, or keep it in a `lazy let`). `pub(read)` on one field of
a `value` does not stop `d.percent = 300` through a `var` outside the type,
though 6.2 says it does, and assigning a field does not run `init` again.

Closed on 31 Dec for 0.5.7, in both compilers (0.5.6 had them; lane 8,
`LANE8-README.md`): plain objects captured by the closures of a `Seq`
handed to a concurrent stage, and the `Seq` used again (`pulled.rs`,
`check/pulled.dovy`); an object seen as its shareable superclass, and
overriding methods that hand a `T` over (`made` in `sharing`); `std.sync`
collections of plain objects (`shared_parts`, `hir/shareable.dovy`: a type
parameter no field names counts as held); types known only late. The
prelude's public functions that hand elements over are found from the five
in `HANDS_T`, not listed by name. A task that keeps another reference to
what it returns is refused by the other checks
(`errors/task_result_kept.dovy`). Not followed yet: a `Seq` that a field
keeps and that also goes to a stage, and a second variable that holds the
same `Seq`.

### Jobs, expiry and counters lane (24 Dec), roadmap 5.6

`packages/flow` (the API), `db/flow` (on Dovy-DB), `cache/flow` (on
Dovy-Cache or Redis, Lua scripts); in `db/core` `expiry.dovy`,
`queue.dovy`, `counters.dovy`; SQL in `db/sql/src/queues.dovy`; groups of
nodes (`keepOn`, `databaseLabels(id, group)`) in `db/cluster`. Guides:
`packages/flow/docs/jobs.md`, `db/docs/queues-expiry-counters.md`,
`packages/flow/docs/on-dovy-cache.md`. Tutorial: `tutorials/18-background-jobs.md`
(`DOVY_TUTORIAL_ONLY=18-` runs it alone). A whole program: `db/examples/jobs`. Benchmark:
`bench/jobs`.

What to know before changing it:
- One open per directory (25 Dec): `holdDirectory` in `db/core/src/db.dovy`
  locks `LOCK`, refused with 55006. A test that simulates a crash without
  closing must reopen a copy of the directory.
- `J/` (queues) and `A/` (counters) keep one version of a key and are read at
  the newest commit by every isolation level (`newestOnly`, `queue.dovy`).
- A value that expires is stored behind a 16-byte stamp. Whatever copies raw
  rows (backup, replica, a moving range) must use `scanStored`.
- `encoding.binary` holds fields by place. A field added to `RangeDef`,
  `RangeEntry` or `Layout` needs its 0.5.0 shape kept (`readRange`,
  `readEntry`, `readLayout`), or clusters on disk no longer open.
- `leaderIn` must name every new request whose reply carries a leader.

Measured on 24 Dec (`bench/results/2026-12-24-jobs-vs-postgres-redis-*`).
What it left open, by how much it would give:
- The SQL server's own cost per statement was mostly round trips between a
  session's fiber and the engine's: about 12 a statement, 10 of them reads,
  many of the catalog. Since 25 Dec a select by key makes one
  (`db/docs/statement-cost.md`, read it before touching `CatalogCache`,
  `Transaction.send` or `Call.fresh`; `Database.engineCalls()` counts them,
  and `db/sql/src/sql_test.dovy` holds the figures). Before and after:
  `bench/results/2026-12-25-statement-cost-before-after-*`. What is left for
  reads is that one trip and the socket: reading in the session's own fiber
  would need the memtable and the tables shared between fibers. Writes wait
  for the sync. The queue's steps were one call each already. Read
  `db/docs/log-sync.md` before touching `Db.clock`, `durable`, `visible` or
  the log's file.
- `db/replicate`'s restore tests can fail with "already open": two of them
  name their directory by the same microsecond (`openDb("tr-src")`).
- Dovy-Cache keeps one Lua interpreter per connection for EVAL, and one for
  the log of a cluster node (`LuaEngine.scriptRunner`). Isolation rests on
  `freeze` (`cache/lua`): a library function that changes a table must take
  it with `checkOpen`, and state a script can set must be put back in
  `eval` or `Interp.restart`. The `jobs` backend is scripts only: 5,690
  jobs ended a second, 1,611 before. What is left is the interpreter, which
  walks the tree. FCALL's libraries are not frozen, only their globals.
- `_ = async { }` waits for the task there: hold it in a variable.
- A full-text or spatial index of a table whose rows expire keeps the
  entries of expired rows (answers are right; the space is not reclaimed).

Seen, not of this lane: "a replica cut off while the log is compacted"
(`db/cluster`) fails now and then under load, and `rejects_test` in
`db/replicate` reads a count just before it is written.

### Validation lane (24 Dec), roadmap 7.4, spec 24.1

- Where it lives: `check/enforce` in both compilers (constructor, assignment,
  copy-in copy-out, `T.checked`, rules of `init`), `hir/constraints` and
  `check/evaluated` (constants checked at compile time), and
  `std/validation`, whose `__ruled`, `__kept`, `__refuse` and `__checked` the
  compilers call. A file that writes a constraint brings the package in
  without an import: `constrains` in both `stdlib` files.
- A decoder of the standard library wraps its reading in
  `validation.decoded<T, E> { ... }`: without it, a broken constraint in the
  input stops the program instead of giving an error.
- The lock proof (`check/effects`) knows which `close` a `use` of a concrete
  type runs; before, any `Closeable` counted, and decoding under a lock would
  have been refused.
- Constraints on type arguments: an annotation is a sibling before the type in
  `TYPE_ARGS`, owned by `Annotated::Place` (`ON_PLACE`), a field and a place
  number (`annotations::place_path`). `T.places` gives them to `std/validation`
  (`placed`, `held`) and to `std/web/openapi.dovy`.
- The program's own constraints: `constraints::declare` (`declareConstraint`)
  makes `isValid`, `message`, `field` and `apply` functions that take the
  annotation's arguments first. A composed one puts what it lists in a layer,
  the high bits of the place number (`annotations::compose`, `layer_of`), so
  it never meets what is written beside it. `T.constraints`, `p.constraints`
  and `p.layers` give them to `std`; `check_pure` refuses an impure `isValid`.
- Errors: `Violation` holds code, args, rejected and key; `std/i18n/messages.dovy`
  has the program's catalogue and the locale in context,
  `std/validation/translations.dovy` the package's own by code. A failure
  never calls `show()`: the compile-time evaluator cannot read a context.
  The compilers know a broken rule of `init` by the `fail` in the prelude's
  `__ruleBroken`. `web.invalid` writes the Problem Details.
- Groups: all of it is in `std/validation` (`Checking`); the compilers only
  give `c.groups()` for a constraint of the program's own and leave one with
  groups out of the constructor. `groups` stays out of `args`.
- Parameters and results: `hir/signatures` in both compilers. A function with
  constraints gets a hidden value type whose fields are its parameters, then
  its result, so every rule about fields holds; `__dovy_checks<n>` is generated
  and called first by the function (`enforce::signature_checks`) and by the
  route of a controller.
- `Check<T>`: `web::checks_of` gives a controller a hidden last field and
  constructor parameter, `__checks_<k>`, for each body type a component
  checks, and `inject` fills it. Injection now compares the type arguments of
  a generic trait, so `List<any Check<A>>` has no `Check<B>`. A default
  argument whose type names a type parameter is allowed in a reflective
  function (`check/reflect`).
- `std/validation/rules.dovy` lists the rules of a type without a value; its
  English messages repeat those of `placed`, and `run/validation_rules` fails
  when the two differ. `std/json/schema.dovy` makes the schemas, for
  `json.schemaOf` and for `std/web/openapi.dovy`.
- `packages/validators` holds the rules tied to countries, as plain functions
  (`isIban`) under one annotation each. Its tables are its own: national forms
  in the small language of `fits` (`postal.dovy`), phone lengths in
  `phone.dovy`. The test `the_validators_package_passes_its_tests` runs it.
- A composed constraint on a type is kept as the layers of a field numbered
  `WHOLE` (65535), which no type has: `T.layers` gives them to `std/validation`.
- `validators` 0.1.0 is published (26 Dec, on the owner's word): tag
  `packages/validators/v0.1.0`, dovy-index commit 68aa038, `tools/index.py
  check` ok; `dovy search iban` and `dovy add validators` work from an empty
  project. Row 7.4 is at 100%.

### Context values (spec 11.9, done 25 Dec)

`ContextKey`, `DefaultKey`, `with`, `testContext`, `clearingContext`,
`@Requires` and `@Binds` are in `crates/dovy_hir/src/prelude.dovy`. A frame
holds its value itself (`ContextHeld<T>`) when `T` is safe to share, else the
key's store does; the prelude alone may test for a type naming a type
parameter (`as? ContextHeld<T>`), which both lowerings substitute. The keys
of the test fakes and of a remote task have fixed numbers (1 and 2).
`@Requires` is `crates/dovy_hir/src/requires.rs` and
`compiler/src/check/requires.dovy`: a walk of each body, plus the wrap that
checks as the function starts. `BINDING` there lists the annotations that bind
a key (`@Auth`, `@Transactional`). `require` names its key because the checker
gives `lazy let k = ContextKey<T>()` its name (`name_key`, `nameKey`): the
constructor's last parameter must stay `name`.

### Security lane (25 Dec), roadmap 7.5

The `security` package of the standard library (spec 24.12), in steps that
each land on their own.

- Done, step 1, the rules on routes: `std/security/security.dovy`;
  `crates/dovy_hir/src/security.rs` and `web.rs`, and the same text from
  `compiler/src/hir/security.dovy` and `web.dovy`. Tests:
  `run/security_routes`, `run/security_methods`, `run/http_middleware_streams`,
  `errors/security_routes`; guide in docs/17-security.md.
- A guard is generated inside each route's function (`__admit` first), and
  the route carries the rule's text (`Router.ruledRoute`); `Router.guarded`
  does it for routes written by hand. `serve` refuses a router with rules
  that `protect` did not mark (`unsafeToServe`).
- Done, step 2, bearer tokens: `std/security/jwt.dovy`; `run/security_jwt`
  (tokens signed by OpenSSL) and `run/security_bearer` (an issuer over HTTP).
- Done, step 3, sessions: `std/security/sessions.dovy`, `run/security_sessions`.
- Done, step 4, the web defences: `std/security/defences.dovy`,
  `run/security_defences`, `run/security_live` (over real connections).
- Done, step 5: `std/security/apikeys.dovy`, `std/security/totp.dovy`,
  `run/security_apikeys`, `run/security_totp` (the values of RFC 6238).
- Done, of step 6: `login.dovy` (OpenID Connect), `passkeys.dovy`,
  `testing.dovy`, each with its `run/security_...`. Passkeys were tested
  against an authenticator written in the test, not a real phone.
- Done, also of step 6: `introspection.dovy`; mutual TLS, in
  `std/net/tls/tls.dovy` (`clients`, `TlsIdentity`) and `mutual.dovy`,
  checked against OpenSSL's client too.
- `@Owned`: the condition is written into the generated SQL between two
  marks (`OWNED_FROM`, `OWNED_TO` in `repo.rs` and `repos.dovy`), which
  become a call of `security.__owned` when the class is written.
- Done, step 7: `std/security/settings/` (its own package, so that
  `security` does not bring in `config`), `passwords.dovy`, `carried.dovy`,
  `dovy explain security` (`route_list`, `routeList`) and `dovy security key
  new` (`apikey.rs`, `apikey.dovy`).
- A key read under a lock may not call `crypto` (it counts as parking), so
  the caller that a remote task brings is checked in `__onArrival`, not when
  the key is read.
- A new file of `std/` goes in two lists: `crates/dovy_cli/src/stdlib.rs`
  and `compiler/src/driver/stdlib.dovy`.
- Done, the last step: `packages/security-ldap`, `packages/security-saml`
  and `packages/security-kerberos` (`security_ldap`... in `dovy.toml`),
  tested by `crates/dovy_cli/tests/security_packages.rs` under both
  compilers. `live/run.sh [DOVY]` of each asks a real server in Docker
  (OpenLDAP; pysaml2 with xmlsec1; two MIT realms); run it by hand after a
  change. Run on macOS only so far. They are ready to be published, and not
  published. `security_kerberos` links with MIT Kerberos, `gssapi_krb5`:
  Homebrew keeps it out of pkg-config's way, so the package names the library
  and not its `.pc` file.
- Left: Argon2id (AWS-LC has none, and no primitive is written here);
  client certificates over HTTP/3 and
  TLS 1.2, and revocation.
- `@TenantId` and `@Owned` go through the same `Scope` in relation loads,
  `history(id)` and aggregates (`run/orm_tenants.dovy`).
- The text of an unknown error reaches the log only, from `web.failure`
  and gRPC's `statusOf`, and the standard error from GraphQL's `failureOf`,
  which may run under the lock of the class.
- Checking `compiler/` with a debug `dovy` takes over 5 minutes in the MIR
  verifier; `DOVY_VERIFY_MIR=0` makes it 12 seconds.

### Configuration in depth lane (26 Dec), roadmap Phase 7, spec 24.3

Done on `main`, in both compilers: settings read from their text
(`memory.ByteSize` in `std/memory/size.dovy`, `Date`, `Instant`,
`http.Url`, and any type that is `@EncodedAs(String)`), with the build's
check of `config/` files knowing byte sizes, dates, instants and URLs;
`wire` loading a `@Derive(Config)` type nothing provides, watching a
`Live<T>`, and building a `@Component(whenConfig = "...")` only when
`config.enabled(key)` is true; `sql.DataSourceConfig` (`std/sql/datasource.dovy`),
from which the PostgreSQL and MySQL drivers provide their `Pool` with a
`@Provides` function.

Tests: `run/config_values.dovy`, `run/inject_config.dovy` (with
`.args`), `errors/inject_config*.dovy`, the `tests/settings` fixtures of
`selfhost_test`, `db-drivers/postgres/checks/postgres_datasource.dovy`.

27 December: `fs.Path` (`std/fs/path.dovy`, `run/fs_path.dovy`) and `Regex`
are settings, and the PostgreSQL and MySQL drivers apply the pending
migrations when `datasource.migrate` asks for it (`applied` in their
`lib.dovy`, tested in `db/server/src/pgwire_test.dovy`). Left:
`whenConfig` components in a `List<any T>` or of a scope other than
`Shared`. Known and not from this lane: in a development build the Rust
compiler prints "the MIR verifier stopped after N states" for
`gatherKeys`, `coerce` and `readProperties` of `std/config`, which
`dovyc` does not, so `selfhost_test` on the settings fixtures passes only
with `DOVY_VERIFY_MIR=0`, as CI runs it.

Native Dovy libraries first (15.10), row at 62%: a facade is a file of
`std/*/compat/`, listed in both `stdlib` tables and in `native.rs` and
`native.dovy`. `yaml` and `json` stay in Python on purpose
(spec/decisions.md). Left: the drivers' facades, which need `[provides]` in
their manifests, `tensor` and `ml`, Dovy-DB, and the registry's checks.

### GPU lane (22 Dec): tensors and training on a device

Goal: a model trains on a GPU without leaving it, and beats PyTorch there.
Spec 27.7 *Tensors on a device* and 27.8 *Training on a device* are the
design. Where things are:

- `std/gpu/gpu.dovy`: `Device.queued()` (launches that do not wait; failures
  told by the next wait), `scratch`/`uploadScratch` (pooled buffers), best()
  = CUDA, ROCm, Metal, CPU. `std/gpu/metal.dovy`: Metal through
  `objc_msgSend`, as ui/metal does.
- `std/gpu/tensor/`: `DeviceTensor` and its kernels (`dt...`; the `...Tiles`
  ones sync and run on CUDA, ROCm and Metal only). Kernel names are global
  to a program: keep the prefix.
- `std/ml/device/`: `onDevice(model, dev)`, `DeviceAdam`, `DeviceSGD`;
  `layers.dovy` has the forms of all but a transformer's and a plain
  convolutional network's layers. Poolings, paddings, channel
  normalizations and convolutions say what they compute as data
  (`Layer.asPlan`, `std/ml/plans.dovy`), one form for each family. A layer
  called with several inputs is reached with `net.part(name)`.
- `crates/dovy_cli/tests/gpu.rs`: every kernel compiled for each backend, and
  `run/gpu_tensor`, `run/ml_device`, `run/ml_device_layers` and `run/ml_device_parts` run on Vulkan (lavapipe:
  `apt-get update && apt-get install mesa-vulkan-drivers libvulkan-dev`) and
  on Metal: on a Mac the real one, elsewhere `tests/gpu/metal/standin.cpp`,
  which answers Metal's messages and runs the Metal source as C++.
  `DOVY_TEST_DEVICE=cpu|vulkan|metal|best` chooses in those programs. A
  merge had dropped a brace from this file, so none of its tests ran from
  f5855f8f to this lane.
- `bench/ai/gpu/run.sh`: the benchmark beside PyTorch, one command, macOS
  included.

`run.sh` first checks on the device that `gpu_tensor` and `ml_device` print
what they do on the CPU, then says on standard error, for each model, the
backend, what products ran on, and the kernels, allocations and waits of a
step. `DOVY_METAL_REFUSE` and `DOVY_METAL_EAGER` steer the stand-in Metal.

Run on real hardware so far, on an M5 Pro: `run.sh` (every check right; steps
2 to 27 times behind PyTorch's MPS) and single products (250 to 314 GMAC/s, 2
to 12 times behind). `bench/PERF.md`, 23 Dec, has both and what was changed
for them, none of which has run on that machine yet: `threadgroup` arrays
Apple's compiler takes, long products in parts (`longProduct` in
`std/gpu/tensor/tensor.dovy`), 32-bit divisions, and Metal Performance Shaders
for products of some size (`std/gpu/metal.dovy`; `MPS_WORK` in
`std/gpu/tensor/metal.dovy`). No CUDA or ROCm machine was reachable.

What to run on a Mac next, and send back whole:

    sh bench/ai/gpu/run.sh --profile 2>&1 | tee profile.txt
    sh bench/ai/gpu/run.sh --products 2>&1 | tee products.txt
    sh bench/ai/gpu/run.sh 2>&1 | tee steps.txt

The first says what each kernel of a step costs (`DOVY_METAL_PROFILE`,
`Device.kernelTimes`), the second what each product ran on and why. If MPS is
still behind PyTorch, try `MPSNDArrayMatrixMultiplication`, which its `linear`
uses.

The GPU tests (`cargo test --release -p dovy_cli --test gpu`) also run on a Mac
with its real GPU, and fail there when Apple's compiler refuses a kernel.

`std/gpu/tensor/metal.dovy` is the product for Apple GPUs, in Metal's own
language (`simdgroup_matrix`); it runs only after it gave the portable
kernel's results on that device, and the benchmark says when it did not.
Metal source is nested loops and branches
(`crates/dovy_codegen_gpu/src/structure.rs`).

What a reverse-mode tape needs of `DeviceTensor` (23 Dec, on branch
`claude/gpu-tape-ops-8977c6` from release 0.5.0; "new" is in
`std/gpu/tensor/tape.dovy` and `cells.dovy`, tested by `run/gpu_tape`):

| Operation | Forward | Backward |
|---|---|---|
| linear | `linear` (bias, activation, sum fused) | `linearBackward`, `linearGradients` |
| add, sub, mul, div, scale | operators, `scaledAdd` | the same; `summedTo` for a repeated operand (new) |
| tanh, sigmoid, silu, relu | methods | `tanhBackward` and so on |
| softmax | `softmax`, `softmaxAlong` | `softmaxBackward`, `softmaxAlongBackward` |
| sum over an axis, of all, mean | `sum`, `mean` | `sumBackward` (new) |
| layerNorm | `layerNorm` | `layerNormBackward`, `layerNormGradients` |
| reshape | `reshaped` | `reshaped` |
| slice | `sliced` (new) | `slicedBackward`, `addSliced` in place (new) |
| pad | `padded` (new) | `sliced` |
| concat | `joined`, four parts a kernel (new) | `joinedBackward` (new) |
| gather rows | `embedded`, `gathered` (new) | `gatheredBackward`, `addGathered` (new) |
| pick one index a row | `picked` (new) | `pickedBackward`, `addPicked` (new) |
| GRU, LSTM cell | `gruCell`, `lstmCell`, row masks (new); `scan` for a whole sequence | `gruCellBackward`, `lstmCellBackward` (new); `scanBackward` |
| attention, key masks | `attention`, `attentionOver` with `mask`, `joinHeads` | `attentionBackward`, `attentionOverBackward`, `joinHeadsBackward` |
| crossEntropy | `crossEntropy`, `crossEntropyRows` (new) | in the same kernel |
| mse, l1, huber, smoothL1, bce | `elementLoss`, weighted (new) | in the same kernel |
| weighted sum | `weightedSum` (new) | the other operand times the sum's gradient |
| row masks, where by row | `maskedRows`, `whereRows` (new) | `maskedRows`, `whereRowsBackward` (new) |
| a tensor read twice | | `addTo` in place (new) |
| depthwise 1-D convolution | `depthwise`, channels first or last (new) | `depthwiseBackward` (new) |
| 2-D convolution | `conv2d`, `convNd` | `conv2dBackward`, `convNdBackward` |
| group norm | `channelNorm` with `groups` | `channelNormBackward` |
| pixel shuffle | `pixelShuffle`, `pixelUnshuffle` (new) | each the other |
| attention over keys and values apart, padding | `attentionBetween` with `seen` (new) | `attentionBetweenBackward` (new) |
| a result to write whole | `uninitialized` (new) | |

Products on an M5 run on its cores' matrix hardware (`TENSOR` in
`std/gpu/tensor/metal.dovy`), older Apple GPUs on Metal Performance Shaders
from 32768 multiply-adds: both sizes and `TRANSPOSED_WORK`, `TENSOR_TERMS`
were measured on an M5 Pro only (`bench/ai/gpu/launch.dovy`). Not run: the new
kernels on Vulkan, CUDA and ROCm, and the stand-in for Metal's new message
(`supportsFamily:`), which CI on Linux does. Left for a tape: fusing chains of
elementwise operations, whose time is the memory's; a cell's two products in
one; gradients of a weight above 2^27 multiply-adds, still the library's.

Training steps on the M5 Pro (23 Dec, the same branch), ms, PyTorch MPS as
recorded that morning: mlp 0.16 (0.48), cnn 0.45 (0.54), gru 3.0 (19.4), lm
0.95 (1.85), lm-large 90 (not measured). `bench/PERF.md` says what did it. The
kernels are `rows.dovy` (layer norm, softmax) and `windows.dovy` (convolutions,
pooling, axes) in `std/gpu/tensor/`; attention is products on Apple GPUs. Each
family has a trial against the portable kernels and a switch:
`DOVY_METAL_ROWS=0`, `DOVY_METAL_WINDOWS=0`, `DOVY_METAL_TENSOR=0`,
`DOVY_METAL_FUSED_ATTENTION=1`. The stand-in runs a SIMD group as one thread, so
it checks their arithmetic, not their sharing among 32. Next, by cost: a GRU
cell's two products and cell in fewer launches (400 a step), lm-large's
products. Convolutions run on the cores' matrix hardware (`coreconv.dovy`,
`bench/ai/gpu/conv.dovy`); `wayOf` in `conv.dovy` chooses, by 3 by 3 windows
measured on an M5 Pro only. `convNd` (groups, dilation, volumes) still unfolds.
`Device.counts` has `memory` and `idle`, the bytes of result blocks and of the
free ones; judge memory by them or the peak footprint, not by RSS.

Several trainings and several GPUs (23 Dec, the same branch; roadmap 5.4,
*Several trainings and several GPUs in one program*):

- State. Everything a device keeps is in `DeviceWork`, `Metal`, `Cuda` or
  `Vulkan`, one of each per `Device.open...()`, shared only with its `queued()`
  view: queue, pooled buffers, pipelines, MPS products, failures not told. The
  trials of MPS and of the two matrix kernels were made once per process on
  the default GPU; now each device makes its own (`Device.refusal`,
  `Metal.mpsRefusal`), at its first product, on a queue apart (`Metal.trial`)
  whose pipelines it keeps. Process-wide on purpose, in `std/gpu`: kernel
  sources and environment switches (constants), `refusals` (which messages
  were printed) and `cpuBlocks` (the CPU's blocks by address), both locked.
- Fibers. `Device`, `GpuBuffer` and `DeviceTensor` are not shareable: an
  `async` that captures one is a compile error. So two models on one GPU from
  two fibers are two `Device`s opened there, one in each fiber; memory is
  pooled for each, and their work interleaves on the GPU. One `Device` used by
  several fibers would need a lock around every launch and a rule for whose
  `synchronize` is told a failure; it was not built. Tested by
  `run/gpu_two_devices`.
- Opening (31 Dec, branch `claude/ui-ai-finish-cee496`). `Device.all()`,
  `list(backend)`, `openAt`, `openId`, `named`, and an index for each
  `open...`; `best()` honours `DOVY_DEVICE`. A GPU's queue, context and
  compiled kernels still last as long as the process (`releaseMemory()` gives
  back only the pool), which a program that opens a device for each of many
  trainings would feel.

Synchronized replicas (31 Dec, `std/ml/device/replicas.dovy`):

- One fiber drives all devices; the queues of the GPUs run at once. A step is:
  each replica's `work` on its rows, `settleGradients`, the weighted average of
  the gradient blocks (each device sums one span, in the order of the
  replicas, then hands it to the others, so every replica gets the same bits),
  the optimizers, then the average of the layers' running statistics.
- A copy between devices waits for the source's queue (`synchronize`), then
  goes by `cuMemcpyPeer` (`hipMemcpyDtoD`) or, where that is refused, through
  the host. Events between queues (`cuStreamWaitEvent`, `MTLSharedEvent`)
  would save that wait; not built, and not worth it before a measurement on
  two real GPUs.
- Blocked: NCCL and RCCL, and any timing, need a Linux machine with two CUDA
  or ROCm GPUs. `DOVY_STANDIN_GPUS=2` on `tests/gpu/cuda/standin.c` checks
  that no GPU is given another's memory; it says nothing of speed.

Vendor kernels and `--device` (31 Dec): `device.load(path)`
(`std/gpu/modules.dovy`); `dovy test --device` in both compilers. CUDA and
ROCm files have only run on the stand-in, and a `.metallib` was only loaded: the
Mac used has no Metal compiler (`xcodebuild -downloadComponent MetalToolchain`),
with which the test makes one and launches it. On a Mac the stand-in for CUDA needs
LLVM's `llc` on `PATH`, ROCm also `DOVY_LLD` (Homebrew's `lld`).

`ml.cluster.DataParallel` (std/ml/cluster/trainer.dovy) has the same step
between nodes on CPUs, with buffers averaged by rows: another way to look at the steps above.

The stand-ins for CUDA and Metal take calls from any thread now, one at a
time, as `run/gpu_two_devices` asks. The Metal one compiles on a Mac with
`-D_XOPEN_SOURCE=700 -D_DARWIN_C_SOURCE`, and `DOVY_METAL_LIBRARY` and
`DOVY_METAL_HEADERS` then run a program on it there.

Masked attention goes through the fused kernels too (`AttentionShape.masked`
in `std/gpu/kernels.dovy`); a device without them takes `dtMasked`.

What a program using `onDevice` costs to build (`run/ml_device`, 4 cores):
dev 15.2 s with no kernel cache and 1.8 s with one, release about 35 s and
27 to 30 s. A release build that takes minutes is a long function that takes
a lambda, copied into each of its calls: `lambda_inline` in
`crates/dovy_mir/src/opt.rs` and `lambdaInline` in
`compiler/src/mir/opt.dovy` hold the limits (`ml_device_layers` was over
5 minutes, now 38 s). The release conformance suite passed in full at
56afa2b9, 63 to 67 minutes a shard with three shards at once on 4 cores. The
device programs were 3% of that; the data-parallel and cluster programs are
the long ones.

Left: quantization-aware training on a device; `DIRECT` and the tile sizes,
which wait for a Mac's `run.sh` output.

`std/gpu/blas.dovy` binds cuBLAS and rocBLAS, found when a product is first
asked for. `tests/gpu/cuda/standin.c` plays the CUDA driver, HIP and both.

Left: `DIRECT` in `std/gpu/tensor/conv.dovy` (when a convolution unfolds) is
a guess to settle on a GPU; fusing chains of elementwise operations a
program writes itself (the layers fuse theirs);
`bf16`; quantization-aware training on a device; `onDevice` on the CPU device is 70 times slower than
the model itself.

LLVM's output for a kernel is kept in `~/.dovy/cache/kernels` by the hash of
its IR and of the tools (`DOVY_CACHE=0` for none, and `DOVY_EMIT_KERNELS`
goes round it). WGSL checks outside loops do not leave the kernel
(`Writer::settle` in `wgsl.rs`): Mesa goes wrong past some eighty exits in a
line.

Found on the way, not fixed: `x as? any SubTrait` on an `any Trait` value
compiles and is always null (`is` likewise).

24. **Faults found by the line-by-line review of the books** (session on the
    owner's Mac, 24 Dec; lanes 2 and 23 for the code). Done:
    - The `?`s and `return`s of a lambda with no written type are checked
      against the result type its body gives (they were not, and
      `{ x: Int -> g(x)? }` stopped the compiler): `leave_lambda` and
      `check_exits` in check.rs, `leaveLambda` and `checkExits` in
      checker.dovy; `run/lambda_inferred_exits`, `errors/lambda_exits`.
    - `T.wrapping(n)` and `T.saturating(n)` of every integer type:
      `int_fitted` / `intFitted` call the prelude's `__wrap_T` and
      `__saturate_T`; `run/integer_wrapping`.
    - Dovy-DB's `alter table ... add column`: `Column.missing` is what the
      rows written before the column read (`Catalog.addColumns`,
      `Session.addColumns`). `drop column`, which the `-- down` part of a
      migration needs, and `alter column ... type` are done since 27 Dec:
      `db/sql/src/reshape.dovy` (`Session.changeColumns`) writes the rows
      again through `Catalog.reshape`, which keeps the row ids, so the
      indexes and keys on the other columns stay as they are. Left:
      `cascade`, types of extensions, and tables that keep their history or
      feed a replication (0A000).
    - Dovy-DB's updatable views (27 Dec): `db/sql/src/updatable.dovy`,
      `Session.throughViews` turns a write on a view into one on its table,
      `with check option` is the first letter of the view's definition
      (`v`, `c` cascaded, `l` local; `m` is a materialized view).
    - The spec no longer promises a lint on star imports: the guide, the
      databases and the examples use them (`import ui.*`, `import dovydb.*`),
      so it would warn on what the documentation teaches.

### Review of the whole specification (27 Dec)

A review of `SPEC.md` and chapters 0 to 33 at commit 839f6947 listed more than
100 points (report: https://claude.ai/artifact/5rS8by9iwPwdnzHg6JDddb; it is a
review, and two of its findings were withdrawn). State:

- **Fixed on main:** broken links, wrong references and stale statements
  (987c7363); five deviations moved into 25.10 (394d4d3a); chapter 11 (a
  task's result, the holder of an unkept task, `RwLock.write`, `Share`,
  `detached`), chapters 2 to 10, 22, 27 and 28, and chapter 24 from 24.3 to
  its end, which the review had not read (thread "project-thread-t1514u").
  One row of `spec/decisions.md` sums the rules these state.
- **Built, both compilers (27 Dec):** Go handles stay on one fiber
  (`golang.GoValue` is a `shared class` for its atomic count, which
  `gohandles.rs` / `hir/gohandles.dovy` treat as not shareable;
  `golang.SharedGoValue`, for the types of `[go] concurrent`, is), and C++
  operators are named `unsafe` methods. Tests: `selfhost_go`
  `both_compilers_keep_a_go_value_on_its_fiber`, `errors/cpp_operators`,
  `errors/unsafe_show`.
- **Waiting for the owner**, four choices between two rules: tensors on a
  device (14.7, 27.6 against 27.7),
  password hashing (17.8, 24.12, 31.11), `@Id` (24.2, 24.6), and the `5s`
  against `200.ms` literals (also `90.days` in 24.6).
- **With the threads that own them:** chapters 19, 32 and 33, 29.11, the
  inferred summaries (11.6, 21.3, and the escape checks of 9.7 and 10.10).
- **Left:** chapters 12 to 18, 20, 21, 23, 26 and 29 to 31 of the report's
  tables; `Config.load` in 19.4; 29.3 still says generic code writes the
  shareable property as a bound, which 11.5 no longer has; the rows of
  `spec/decisions.md` after its licence line (from line 701) belong in the
  table above it; most "Not yet" lists of chapter 24 are not in 25.10.
- **To build, now listed in 25.10:** the check that shared objects form no
  cycle (10.5), `@Component` as a `shared class` without the keyword, `wire`
  closing its components, `@Header` and `@Cookie`. To write:
  `errors/task_result_kept.dovy` (11.5).
- **The site pages were not regenerated** (`site/spec/*.html`,
  `site/llms-full.txt`): that needs
  `DOVY_BLESS=1 cargo test -p dovy_cli --test tutorials`, a build of the
  compiler, which is not run on the owner's Mac. A cloud lane does it.

27. **zlib in Dovy** (cloud thread, 30 Dec; `std/compress/{inflate,huffman,
    pack,plan,sums}.dovy`, `bench/zlib`). DEFLATE, zlib and gzip written
    again, with levels 0 to 9 and no `unsafe`. Both compilers prove the
    places of `Simd.load` and `store` (32.9) and make a list unique once
    before a loop that only reads and writes it. Proved: the accesses of the
    hot loops are in range. Tested only: that the format is right, by
    exchange with zlib in both directions and by broken streams. The
    comparison and its figures: `bench/zlib/README.md`. Results:
    `bench/results/2026-12-30-zlib-linux-x64.md`. Left: levels 1 to 4 and
    files of 4 kB against libdeflate, and a profile (`--pgo`) slows
    levels 5 to 9 by a third with Clang 23, whose `select-optimize` pass
    makes branches of them (`-mllvm -disable-select-optimize` undoes it).

### Dovy-UI on types the compiler checks (31 Dec), lanes 6 and 7

- Branches `lane6-modern-stream-ui`, then `lane7-ui` on top of it, both in
  `main` through `speed-joined`. `LANE6-README.md` and `LANE7-README.md` at the root hold the
  figures, the API changes, the gaps left in the compiler and what is left.
  Lane 7 was ended by the owner with the suite `selfhost` half run: finish it
  before a merge.
- `ui/core`: 1705 conditions checked at run time became 301. An `Element` is
  a `u32` below 4,194,304 and an arena has a page for each, so a read of the
  tree needs no check. `ui/vulkan`, `ui/d3d12`, `ui/metal`, `ui/shell-web`,
  `ui/examples/tasks` and `3d/ui` are on `unproved-condition = "deny"`.
- The compiler of these branches is needed: `const` values, products of
  bounded values, arrays, branches and counts are known to its proofs.
- `ui/bench/cpu` measures `ui/core` without a GPU. Three things that made a
  frame slower: a `requires` that is not proved, asked at each pixel (it is
  computed in 128 bits); a method of a `shared class` that calls another of
  its own, which takes the lock twice; and a large value given back by a
  function that is not `@Inline`.

### Counting less (31 Dec), branch `claude/rc-fast-path`

- **Done:** `taken` (`crates/dovy_mir/src/taken.rs`, `compiler/src/mir/taken.dovy`):
  `let first = task.input` and then `task.input = first.link` count nothing.
  Plain `richards`: 75.3 to 67.4 billion instructions (10.6% fewer), 11.4 to
  10.5 billion cycles, on a Mac. `cd`, `deltablue`, `havlak`, `inventory` and
  `json` run the same number of instructions as before.
- **Tried and not kept:** a shorter release sequence for the header of today
  (3.7% of the cycles of plain `richards`); leaving out the test of whether a
  list is shared (list literals need it: a program crashed).
- **What counting still costs:** plain `richards` with no counting at all takes
  6.3 billion cycles. The counts left are in reads that give an object back
  (`return tasks[i]`), in loops over linked objects and in `append(p, works)`.

### The joined speed work (31 Dec), `speed-joined`

In `main`, with the task and lock work of `claude/project-thread-zihph5`. Lanes 1
to 12 are in it; `SPEED-JOINED.md` has the figures, the suites and the failures
that are open. A list is never null where it is read: whatever empties one must
leave `empty_list()` (`emptyList()`), also after a runtime function that leaves
null, as `dovy_rt_take_text` does.

### Numbers and vectors (31 Dec), branch `lane1-numbers`

In `main` through `speed-joined`. `LANE1-README.md` has the figures, the
tests and what is left. `lower/nest.rs` and `lower/nest.dovy` prove the indices
of short loops once, before the loop around them. The branch
also repaired `carry_plan` in `affine.rs` (`carryPlan` in `affine.dovy`), which
carried an element from turn to turn although the loop also wrote the list
elsewhere and gave wrong results.

### Tasks, channels, the scheduler and the web server (31 Dec), branch `lane11-tasks-web`

In 0.5.7 through `speed-joined`. `LANE11-README.md` has
what was joined (the runtime after 0.5.7, the web server, the scheduler part of
the Dovy DB branch, builds at once with its test), the figures with C and Rust
beside, the tests and what is left. One repair that `main` needs in any case:
a program with other errors is still told what its tasks share through a field
whose type is not written (`sharing::late`, `sharedLate`; it was why
`shared_channel` lost two messages). Whoever takes the repair of small shared
classes of one family (`8c36d7a`) needs the branch's version of `shortenLocks`
in `compiler/src/mir/lockorder.dovy`: the first one did not compile. The `db/`
changes of
`after-057-dovy-db-one-row-writes` are left for lane 5.

### Finishing 5.4 and 5.5 (31 December)

Done, Dovy-AI: several GPUs in one program and replicas of a model on them;
`device.load` for a vendor's kernels; `dovy test --device`; `sin` and `cos` on
vector lanes and several results in `@Fused` functions.

Dovy-UI is on the branch `claude/ui-finish-mac`, not merged here: it is
`lane9-ui-finish` with a macOS window that goes in and out of full screen from
the program, and the checks a Mac can run. `hand-check.sh notch` passes there
on a MacBook with a notch (AppKit puts the full-screen window below the
housing, so the safe area is 0), and `sim-check.sh` in the iOS Simulator.
`lane7-ui` (the text shaper and the renderers rewritten) and `lane9-ui-finish`
are in `main`.

Blocked, with what each needs:

| Row | Needs |
|---|---|
| 5.4 `gpu`: runs and measurements on CUDA and ROCm | a machine with an NVIDIA GPU, one with an AMD GPU |
| 5.4 several GPUs: NCCL, RCCL, timings | a Linux machine with two GPUs |
| 5.4 benchmark: accuracy and the largest batch on CUDA | the same NVIDIA machine |
| 5.4 `.metallib` kernels launched | Xcode's Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`) |
| 5.4 Hugging Face pipelines | a Python with PyTorch and `transformers`, and one small model |
| 5.4 Jupyter's kept process | Windows, and Linux with musl |
| 5.5 desktop: real keyboard and mouse, VoiceOver, a drag to another program | a person, or the Accessibility permission for the terminal |
| 5.5 desktop and live reload on Windows, Vulkan memory | real Windows with MSVC; a real Vulkan GPU |
| 5.5 mobile: signing, and runs on devices | an Apple developer account, an iPhone, an Android phone |

Not blocked and not done: MLIR's `dovy.kernel` dialect, fusion without
`@Fused`, linear algebra through MLIR; fusing a program's own chains of
operations on a device; the per-backend packages, `[gpu] sources`, mixed
precision for what the backward pass keeps, each variant compared with the
portable result under `--device`; the benchmark's accuracy and largest batch on
Metal; genta's text tasks; in Dovy-UI, motion that
goes on while the program is busy on the other systems than the Mac and iOS.

A scroll begun on a Mac while the program is busy waits until it is free: a
limit the owner decided to keep (1 January; 30.3). AppKit gives events to the
main thread alone, so lifting it means running handlers on another fiber while
the main one takes the scroll events, and then a program whose handlers call
AppKit, or that embeds native views, would break.

The checks that need a Mac run on one of GitHub's, free for a public
repository, with no workflow to add (at most 5 Macs at once, releases first):
`gh workflow run ci.yml --ref BRANCH -f target=macos-arm64 -f
probe='ui/tools/mac-checks.sh'` (`metal`, `shell`, `window`, `ios`, all by
default). First run on `claude/ui-mac-busy`: 53117143565.

Checks `claude/ui-complex-scripts` still needs, off the owner's Mac:

- iOS: nothing, `ui/shell-ios/sim-check.sh` passed on a Mac of GitHub's
  (1 January, run 53117143565), with the tests of `ui/metal` (10) and
  `ui/shell-macos` (7).
- macOS: `ui/shell-macos/check.sh` whole, and the tests of `ui/metal` and
  `ui/shell-macos`: `addressOf` moved from the shell to `ui/metal` after the
  last run (the `gliding` part passed on Metal and on the CPU before it).
- The five tests of `ui/shell-web` in Firefox: the machine that ran the others
  had none (`DOVY_FIREFOX` names one; `DOVY_WEB_REQUIRED=1` makes them fail
  rather than skip).
- On Wayland, keys, files dropped from another program and the clipboard
  (three tests of `ui/shell-linux`): a headless sway has no keyboard, so the
  tests say so and pass. They want a compositor with a real keymap;
  `wtype`'s own lacks the letters.
- Direct3D 12 on Windows itself: `ui/d3d12` and `ui/shell-windows` passed under
  Wine on a software Vulkan.

Passed on Linux on 1 January, on lavapipe, Xvfb and a headless sway: `ui/core`
264, `ui/vulkan` 15 and `ui/shell-linux` 34 (again with `uivulkan` under the
validation layers, no message; the screen reader's part needs
`at-spi2-core`, `python3-pyatspi` and `dbus-run-session`), `ui/shell-web` in Chromium 13, `ui/d3d12` 11
and `ui/shell-windows` 15 under Wine. A web program of a text and a button is
772,285 bytes compressed, against 725,576 on `release-0.5.7`: 46,709 more,
59,399 before the shaper was made smaller. What is left is its code. Give
each of these suites an X display of its own: they move the pointer.

Indic, Khmer and Myanmar shaping is on `claude/ui-complex-scripts` (made on
`release-0.5.7`, kept out of 0.5.7, for 0.6). `ui/core/tools/compare_shaping.sh
FONT WORDS` compares it with `hb-shape`; the words come from
`tools/shaping_words.py`, the table of categories (`scripts.dovy`) from
`script_classes.pl` and `script_table.py`. Compared on Linux with
HarfBuzz 15: 130,682 words in 32 fonts, Malayalam in 12 of them with no word
different. 13 differ: a lone Vedic accent (HarfBuzz cannot tell its script),
`ဦ` in a text without any mark (HarfBuzz leaves it in two glyphs there, one
otherwise), and a mark one unit off in a made-up Khmer word. Fonts with CFF
outlines (`.otf`, some `.ttc`: Kohinoor, Tamil Sangam MN) are not read.

On a busy Mac two tests of `db/core` pass their limit of 60 seconds, with
`main`'s compiler too: "intents that came and went leave nothing behind them"
and "a transaction that is open, and a slot, still see the intents deleted
after them" (`passing_test.dovy`; thousands of small transactions). They make
`selfhost_test` fail there, at `core`; the rest of it passes with that project
left out.

The Done figure of 5.4 is 86%, the weighted average of the rows of its two
tables: 74% for the first (weights of 100%), 98% for the bindings of data
science libraries (another 100%). The several-GPUs row still has no weight.

### Reference counts: results lent (31 December)

- Done, both compilers: a function lends its result when nothing it runs
  assigns a field on the way to what it gives, with variables of its own
  and other work before (`lower/lending.rs`, `lower/lending.dovy`), and a
  trait member called on `any Trait` does when every implementation does
  (`lent_slot`): the tables hold the `$lent` versions and a caller that
  keeps the result counts it. `run/lent_results`.
- Measured in instructions (callgrind): `bench/apps/richards` 1,432 M to
  1,101 M at size 100 (C 309 M, Rust 456 M), `mapreduce` 1,951 M to
  1,546 M at size 300000; deltablue, havlak, inventory, interpreter, json,
  graph, logs and cd unchanged.
- Left in richards: the packets taken out of a field and put in another
  (`let first = works ?? ...`, `works = first.link`), which the
  count-removal pass of `taken.rs` is for; then the checks on list
  elements, the overflow checks and the 10 instructions each call spends
  on its frame and stack test.
- To test a change of this kind in minutes: diff `dovy mir` of the
  conformance programs under an unchanged compiler and the new one, run
  only those that differ, without `--verify-mir` for those that import the
  cluster or HTTP library (2 minutes each with it).

### Dovy-UI checked on a Mac (31 December, branch `claude/ui-finish-mac`)

`lane9-ui-finish` with a macOS window that goes in and out of full screen from
the program (`AppWindow.setFullScreen`). In 0.5.7.

- `ui/shell-macos/hand-check.sh notch` passes on a MacBook Pro. AppKit puts the
  full-screen window under the housing (949 of 982 points), so the safe area is
  0, not the housing's 32: the script now accepts both, and asks for no
  permission when `notch` is its only part.
- `ui/shell-ios/sim-check.sh` passes in the iOS Simulator (iOS 27). The CLI
  needs `DOVY_RUNTIME_TARGETS=aarch64-apple-ios-sim` and rustup's cargo in
  `DOVY_RUNTIME_CARGO`.
- `RELEASE=1 ui/shell-ios/sim-check.sh` and, on an Android 15 emulator,
  `apk.sh -a arm64-v8a -r` then `emulator-check.sh` pass, on Vulkan and on the
  CPU. Three faults of release builds were repaired for that: a project built
  with `--release --target T` went to `target/T/dev/release` and goes to
  `target/T/release`, where the scripts look (both compilers); clang refused
  the triple `aarch64-apple-ios-sim` (both compilers); the objects of a larger
  program for iOS were combined with `ld.lld`, which does not read Mach-O (the
  Rust compiler). `dovy build --release --target ios-arm64` links; nothing was
  signed or put on an iPhone.
- `ui/shell-macos/check.sh` passes, 49 of 49 on Metal and on the CPU.
- `dovyc` has no iOS toolchain: it asks for a sysroot instead of finding
  Xcode's SDK, and given one its link misses `dovy_rt_main_closed`.
- For Android on a Mac, `ld.lld` must be on the PATH or in `DOVY_LLD`.
- Motion while the program is busy (`ui/core/src/stage.dovy`, package `ui`;
  `ui/metal/src/standin.dovy`): after each frame with a fling or a spinner in
  it the macOS shell keeps a shareable copy (`Window.hold`), and lends it to a
  second fiber around everything that may call the program
  (`AppWindow.lent`). That fiber draws only when the program is 1.5 frames
  late, on the same CAMetalLayer, with a `Gpu` and `Renderer` of its own opened
  then; `Stage.rejoin` takes the drawing back and `Window.rejoined` moves the
  list on, the queued momentum events paying for what was already shown.
  Check: `DOVY_CHECK_ONLY=gliding` in `ui/shell-macos/check`. AppKit gives
  events to the main thread only, so a scroll begun while the program is busy
  cannot start. Next: value animations, then iOS (same layer, same renderer),
  Windows and Linux.
- An autorelease pool belongs to its thread. `Objc.pool` now runs on the
  runtime's dedicated thread, one at a time, when the fiber is not the main
  thread's own: the Metal tests, which open pools in parallel fibers, crashed
  in `objc_autoreleasePoolPop` on every run before. `openWindow` pins its
  fiber to the main thread, as the Windows shell does.
- With the screen locked the system gives an accessibility client the
  application in place of its windows: that part of `check.sh` is skipped then.
- Left on a Mac: `hand-check.sh input voiceover drag`, which needs the
  Accessibility permission and nobody touching the machine for a minute; and
  `device.sh`, which needs an iPhone, a team and its profiles.

## Deploying dovy.cc

- **The `deploy-site` workflow is disabled (owner, 2026-12-22).** Its slow
  upload from GitHub, with lftp deleting each page before sending it again,
  left dovy.cc showing a bare directory listing for over 15 minutes after a
  merge. `./deploy.sh` on the owner's Mac is the only way the site is
  published. Never re-enable the workflow. Pages now go up through a
  temporary file renamed over the old one (`xfer:use-temp-file`); release
  archives are sent directly. Secrets `OVH_FTP_USER`, `OVH_FTP_PASSWORD`
  stay; never print or commit them.
- The job often waits for hours behind CI on free runners. The fast path is
  `./deploy.sh` on the owner's Mac: a fresh clone of main into a temporary
  folder, `.deploy.env` copied from the Mac checkout, and the password in the
  Keychain item `dovy-deploy`. It takes under a minute. Cloud sessions reach
  the Mac through Remote Control.
- `deploy.sh` puts the uncommitted `site/` edits of the folder it runs in on
  top of main, never changes that folder and never stops because main moved on
  (owner, 29 Dec: a change made in the folder can always be deployed). Pages
  are merged, and where both changed the same lines, or the same video or
  image, the folder's go up; only a mere older copy of main's file gives way.
  Test: `python3 tools/test_deploy.py` (it only stages).
- Hazard: `deploy.sh` mirrors with deletion. The Mac working folder has site
  work that isn't committed (`site/newsletter.php`, `site/videos/`, pages that
  embed the video). A deploy from main deletes those from dovy.cc, so after
  one, re-upload them add-only until they are committed.
- Sections with a page of their own (owner, 17 Dec: readable addresses for
  SEO and sharing, no `page.html#section` links): `dovy-db.html`,
  `dovy-cache.html`, `dovy-stream.html`, `dovy-ai.html`, `dovy-ui.html` (from
  the sections of `ecosystem.html`, plus each product's guide list) and
  `cross-platform.html`, `language.html`, `benchmarks.html`, `roadmap.html`, `get-started.html`, `why-dovy.html`,
  `newsletter.html` (from the sections of `index.html`). They are generated
  (`SECTION_PAGES` in `crates/dovy_cli/tests/tutorials.rs`): edit the section
  in `index.html` or `ecosystem.html`, then bless. Old anchors redirect by a
  small script in those two pages; the test
  `no_page_links_to_a_section_that_has_its_own_page` rejects new links to them.
- No Redis or Kafka comparison charts on dovy.cc (owner, 17 Dec: Dovy loses
  those). The Dovy-Stream vs Kafka 4.4.0 chart was taken off `ecosystem.html`
  and `dovy-stream.html`; its numbers stay in `bench/` and the docs' status
  page. Don't put either back until Dovy is faster (owner, 17 Dec 21:22Z):
  once a run shows Dovy-Stream beating Kafka (or Dovy-Cache beating Redis),
  its chart returns on its own product page (`dovy-stream.html`,
  `dovy-cache.html`) with only that product's benchmark, and the benchmark
  page (`benchmarks.html`) shows every benchmark, these included.
- Site pages under `site/docs/` are generated from `docs/` with
  `DOVY_BLESS=1 cargo test -p dovy_cli --test tutorials`.
- **Short first, "Read more" for the rest** (owner, 27 Dec: "all docs must be
  fixed"). Every documentation page shows a short, plain version, and folds
  the detail. The short versions are hand-written in `spec/short/`,
  `docs/short/` and `<product>/docs/short/`, one file per page: `## Intro` for
  the opening, then `## 33.4` or the exact title of an unnumbered heading;
  `{example}` and `{table}` stand for the section's next code block and
  table. A section without one shows its opening, cut by the generator
  (`past_the_opening`), except in the tutorials and the installation pages,
  whose steps all show. When you add or change a section, update its short
  version; the render fails on a key whose heading no longer exists. Never
  shorten the rules in `spec/*.md` themselves for the site's sake.
- Give each code block its language: `code_class` in the generator chooses
  the colours (`site/common.js`) from it, and guesses for a block without one.

## Releases and packages

State on 2026-12-25: **Dovy-UI's desktop windows are published** (with the
owner's yes): `ui`, `uimetal`, `uid3d12`, `uivulkan`, `uishellmac`,
`uishellwindows`, `uishelllinux` 0.2.0 and `jobs` 0.1.0, dovy-index ab961d7,
from v0.5.2. `tools/release/ui_packages.py` makes them: a release commit
beside main where `path` dependencies are versions, tagged per package. The
window opens on macOS, Windows and Linux with the 0.5.2 release. Not
published: `dovydb*`, `dovycache*`, `dovystream*`, `dovy3dui`, the mobile and
web shells (all have `path` dependencies). Found on the way: a package that
depends on two shells does not compile, since members added to types of the
same name (`AppWindow`) in two packages clash; and the macOS archive of 0.5.2
carries only its own runtime, so `--target windows-x64-gnu` or `linux-arm64`
fails there.

State on 2026-12-20 19:30 UTC: **the package registry is live.** Index
`github.com/nassimus26/dovy-index` (public, from `registry/index-template`;
its `check` and `pages` workflows pass; search page
https://nassimus26.github.io/dovy-index/). It is the compiled-in default from
main 56dd6c51 on (`DEFAULT_INDEX` in crates/dovy_pkg/src/registry.rs and
compiler/src/driver/registry.dovy); a `dovy-lang` organization can take it
over later by transfer (GitHub redirects). First entries, all 0.1.0, tagged
`<dir>/v0.1.0` on 56dd6c51 of this repo: ui, postgres, mysql, sqlite, mongo,
migrate, kafka, xgboost, lightgbm, onnxruntime, keystore_java (`dovycache`
waits: path dependency on dovylua). To publish a new version of one: bump its
`dovy.toml`, merge, tag `<dir>/vX.Y.Z`, push the tag, then from its folder
`dovy publish --index <clone of dovy-index>`, `python3 tools/index.py check`,
commit and push the index. Once its `pages` workflow is done, run
`python3 tools/packages_page.py` here, commit the two pages and deploy: the
packages on dovy.cc (`ecosystem.html#packages` and the home page) are written
from the registry, and `python3 tools/test_packages_page.py` fails while a page
and the registry differ. Give a new package its group, title and guide in
`GROUPS` of that tool. Checked from an empty project: `dovy search`,
`dovy add migrate` and `dovy add postgres` resolve and lock; building needs a
toolchain from main (std/sql members added after 0.3.0). **Version 0.4.0 is
bumped on main (96c700ac); `gh release create v0.4.0` was refused by the
Mac's auto mode and is left to the owner**; notes as in the release flow
below. After it: dispatch bump.yml and publish.yml as for 0.3.0.

State on 2026-12-18 15:00 UTC: **v0.3.0** created (target 16dd099a, from the
Mac). Its first release.yml run failed in both `musl` jobs: the smoke test ran
`dovy-stream --help`, which v0.3.0's dovy-stream refuses ("unknown option").
Fixed on main (40f44285: `--help` in dovy-stream, and the test accepts a
refusal too), then release.yml was dispatched from main with `tag=v0.3.0`
(run 50313431759): every job passed, the images are on ghcr.io (amd64 and
arm64) and all four GHCR packages are public. Quay.io and Docker Hub are
skipped until their secrets exist. `bump.yml` and `publish.yml` were
dispatched for v0.3.0. **dovy-intellij.zip is not attached**: the Mac's
auto-mode classifier refused `editors/release-intellij.sh`; run it from a
worktree of the tag, then regenerate SHA256SUMS over all assets.

State on 2026-12-16 21:00 UTC: **v0.2.0** created (target 67037b7c, from the
Mac through Remote Control; notes in project file dovy/release/v0.2.0-notes.md).
release.yml: Linux, Windows and macOS x64 builds done, macos-arm64 was still
queued; dovy.vsix and dovy-intellij.zip attached. The VS Code Marketplace step
failed ("token could not be exchanged for publisher nmoualek": check the
trusted-publishing policy on marketplace.visualstudio.com, or add a VSCE_PAT);
it is now continue-on-error so Open VSX runs. After the checksums job, check
SHA256SUMS covers dovy-intellij.zip, then dispatch
`gh workflow run bump.yml --repo nassimus26/homebrew-dovy -f tag=v0.2.0` and
`gh workflow run publish.yml --repo nassimus26/dovy-packages -f tag=v0.2.0`
(the Mac Remote Control session was told to do all this and submit winget with
`komac submit`; confirm it did). New channels on 16 Dec: Docker image
ghcr.io/nassimus26/dovy (release.yml `docker` job; the first push makes a
private package: make it public in the package settings), and a Nix flake in
dovy-packages (`flake.nix`, `nix/sources.json` rendered by
render-manifests.py, tested by `nix.yml` on Linux x64/Arm and macOS: passes
with 0.1.1). The hourly schedules of the tap and packages repos are unreliable,
so dispatch them by hand after each release until `PACKAGES_TOKEN` is set.
The tap's `brew style` runs a different shfmt on macOS and Linux runners,
which disagree on where a function's brace goes: `scripts/render-formula.sh`
has no shell function for that reason. Check it with `brew style` before pushing.

### Every way to install, and where it lives

| Way | Command | Source of truth |
|---|---|---|
| Homebrew (macOS, Linux) | `brew install nassimus26/dovy/dovy` | repo `nassimus26/homebrew-dovy`: `Formula/dovy.rb`, written by `scripts/render-formula.sh TAG SHA256SUMS` |
| Install script (macOS, Linux) | `curl -fsSL https://dovy.cc/install.sh \| sh` | `site/install.sh` (to `~/.dovy/bin`, checks `SHA256SUMS`; `--version`, `--dir`, `--modify-path`) |
| Install script (Windows) | `irm https://dovy.cc/install.ps1 \| iex` | `site/install.ps1` (to `%USERPROFILE%\.dovy\bin`, user `Path`; `DOVY_VERSION`, `DOVY_INSTALL_DIR`, `DOVY_NO_MODIFY_PATH`) |
| apt (Debian 12+, Ubuntu 22.04+) | `curl -fsSL https://dovy.cc/apt.sh \| sudo sh` then `sudo apt install dovy` | `site/apt.sh` (checks the key fingerprint); repository built by `nassimus26/dovy-packages` |
| dnf (Fedora 36+, RHEL 10+) | `/etc/yum.repos.d/dovy.repo` from `https://nassimus26.github.io/dovy-packages/rpm/dovy.repo` | `nassimus26/dovy-packages` |
| Scoop (Windows) | `scoop bucket add dovy https://github.com/nassimus26/dovy-packages` then `scoop install dovy` | `bucket/dovy.json` in dovy-packages |
| winget (Windows) | `winget install NassimMoualek.Dovy` | manifests in dovy-packages `winget/`; **not yet submitted** to microsoft/winget-pkgs (needs a PR from the owner's account, then the optional `WINGET_TOKEN` secret automates updates with komac) |
| Nix (macOS, Linux) | `nix profile install github:nassimus26/dovy-packages` | `flake.nix` + `nix/sources.json` in dovy-packages |
| Containers | `docker run --rm -v "$PWD":/work ghcr.io/nassimus26/dovy run`; also `dovy:alpine`, `dovy-db`, `dovy-cache`, `dovy-stream` | release.yml `musl` + `images` jobs, `tools/packaging/{Dockerfile,Dockerfile.alpine,server.Dockerfile,build-musl.sh}` |
| By hand | archives on the release page | `.github/workflows/release.yml` |

Container images (from 0.3.0; added 12-17): the `musl` job builds on
rust:alpine (x64 and arm64 runners) a static `dovy` for musl
(`dovy-linux-*-musl.tar.gz`) and the servers `dovy-db` (db/node, new on
12-17), `dovy-cache`, `dovy-stream` as static programs
(`*-linux-{x64,arm64}.tar.gz`, attached to the release); the `images` job
packs them, without compiling, into `dovy` (Debian), `dovy:alpine` and the
three servers on `scratch`, multi-arch, pushed to ghcr.io always, and to
quay.io / docker.io when the secrets QUAY_USERNAME+QUAY_TOKEN /
DOCKERHUB_USERNAME+DOCKERHUB_TOKEN exist (namespace variables
QUAY_NAMESPACE / DOCKERHUB_NAMESPACE, default nassimus26). New GHCR
packages start private: make each public in its package settings. The list
of images is on dovy.cc Get started (#images) and in
docs/24-tools-and-plugins.md "Container images". Locally, Alpine's apk
mirrors are blocked in the cloud container: run build-musl.sh with
DOVY_NO_APK=1 (rust:alpine already has gcc and musl-dev) and pass the
proxy and its CA (CARGO_HTTP_CAINFO).

All docs that list these: README Quick start, `docs/01-getting-started.md`
section 1, `docs/24-tools-and-plugins.md` "Install the dovy command",
`tutorials/01-hello-dovy.md`, the home page Get started tabs
(`site/index.html`, tab script in `site/common.js`), and
`docs/ai/dovy-essentials.md` (which feeds llms.txt and the skill). Change them
together and re-bless the site pages.

### How a release flows

1. Bump the version in the workspace `Cargo.toml`,
   `crates/dovy_runtime/Cargo.toml` (it has its own `Cargo.lock`),
   `editors/vscode/package.json` and `package-lock.json`,
   `editors/intellij/gradle.properties`; `cargo update -w`; merge to main.
2. On the Mac (cloud sessions cannot create releases: the API refuses):
   `gh release create vX.Y.Z --repo nassimus26/dovy --target <main sha> --title "Dovy X.Y.Z" --notes-file NOTES --latest=false`,
   and `gh release edit vX.Y.Z --latest` only when all its files are there (see Release 0.5.5).
   Never mark it as a pre-release: `releases/latest` skips those, and so does
   every channel.
   Then change the version, and its link, under "Install" in `site/index.html`
   and `site/get-started.html`: they name the version to install.
3. `release.yml` (on publish) builds `dovy-<target>.tar.gz|.zip` for six
   targets, `dovy_X.Y.Z_{amd64,arm64}.deb` and `dovy-X.Y.Z-1.{x86_64,aarch64}.rpm`
   (`tools/packaging/build-deb.sh`, `build-rpm.sh`; the .deb is installed and
   run on the runner), `dovy.vsix`, then `SHA256SUMS`, then the `channels` job.
4. IntelliJ: on the Mac, from a worktree of the tag,
   `editors/release-intellij.sh vX.Y.Z`; if it lands after the checksums job,
   regenerate `SHA256SUMS` over all assets and re-upload it.
5. Channels: `channels` dispatches `dovy-release` to homebrew-dovy and
   dovy-packages if the `PACKAGES_TOKEN` secret exists (a fine-grained token
   with Actions: write on both; **not set yet**). Without it, both repos poll
   hourly (`bump.yml` at :23, `publish.yml` at :41).
   - homebrew-dovy `bump.yml`: renders the formula, installs it, runs
     `brew test` and `brew audit --strict` on Linux, pushes, then `test.yml`
     installs it on macOS arm64, macOS x64 and Linux.
   - dovy-packages `publish.yml`: `scripts/fetch-packages.sh` (3 newest
     releases with Linux packages, checked against `SHA256SUMS`),
     `scripts/build-repos.sh` (apt `InRelease`/`Release.gpg` and signed rpms
     plus `repomd.xml.asc`), `scripts/render-manifests.py` (Scoop and winget),
     deploys GitHub Pages, then installs from the live repos on Ubuntu
     22.04/24.04 (x64 and Arm, one via `apt.sh`), Debian 12 and Fedora.
   - Re-run either by hand from its Actions tab with a tag (and `force`).

### Toolchain downloads in the editors and `dovy toolchain` (22 Dec)

Owner's request: a dialog listing the Dovy releases with their versions, as
IntelliJ and Android Studio download a JDK. Done and merged:

- IntelliJ (`editors/intellij/.../toolchain/`): `DovyDownloadDialog.kt` (every
  release, newest first: version, date, size, source, downloaded, fits
  `[package] dovy`; pre-releases and nightlies behind a checkbox; download with
  progress, SHA-256 checked, used for the IDE or the project), opened from
  Settings > Dovy "+", Tools > Download Dovy Toolchain… and the toolchain
  notification. Settings > Dovy is now a project configurable: the toolchain
  list (downloaded, PATH, `target/{release,debug}/dovy` in or above the
  project, Add Local…; "−" deletes a downloaded one), one choice for the IDE
  and one per project (`DovyProjectSettings`, workspace file).
  `ToolchainModel.kt` holds the logic with no IntelliJ classes.
- VS Code (`src/toolchain.ts`, `src/toolchainui.ts`): Dovy: Select Toolchain,
  status bar item with the version, the notification; sets `dovy.path`.
- CLI (`crates/dovy_cli/src/toolchains.rs`): `dovy toolchain list [--all]
  [--local] | install [VERSION|latest|REQ] | use [VERSION] | remove | which`;
  `use` links `~/.dovy/bin/dovy`. Rust compiler only: **port to dovyc left**
  (selfhost has no comparison for it yet).
- Android Gradle plugin: `dovy { toolchain = "0.4.0" }`.
- One store for all: `~/.dovy/toolchains/<version>` (`$DOVY_HOME/toolchains`),
  beside the CLI's `llvm/` and sysroots (only folder names that parse as
  versions count as toolchains).
- Sources: GitHub releases API, and the dovy.cc mirror
  `releases/index.json`, written by `tools/site/release_index.py` from
  `deploy.sh` (and so by the deploy-site workflow, which now also runs after
  each Release workflow). The newest stable release's archives (and newest
  nightly) are copied to dovy.cc only with `DOVY_MIRROR_RELEASES=1` (default 0: the host has no room for them); lftp
  uploads them only when changed. **The mirror is live only after the next
  deploy.** No nightly builds exist yet; the clients show a `channel:
  "nightly"` entry of the index when one appears. `DOVY_RELEASES_MIRROR`
  names another index.
- Tests: fixtures in `editors/test/fixtures` (GitHub answer recorded 22 Dec,
  mirror index), shared by `ToolchainCatalogTest.kt`, `DovyToolchainSettingsTest.kt`,
  `scripts/test-toolchain.mjs`, `toolchains.rs` tests and
  `tools/test_release_index.py`.
- Testing the IntelliJ plugin in a cloud container (environment "dovy" now
  allows the JetBrains hosts): download `ideaIU-2026.1.tar.gz` from
  download.jetbrains.com, copy `editors/intellij` (with `grammar`, `icons`,
  `test`) to a scratch folder, add stand-ins for Android Studio's
  `com.intellij.platform.lsp.api` classes (`LspClient`,
  `LspIntegrationProvider`, `ProjectWideLspClientDescriptor`,
  `LspClientManager`, `lsWidget.LspClientWidgetItem`), which IDEA lacks, and
  run `./gradlew test -PplatformLocalPath=<ide>`. 30 tests passed so on 22 Dec.

Publishing (owner, 22 Dec: "publish the plugins when they are ready"): the
plugin is **not on the JetBrains Marketplace** (checked 22 Dec: `dev.dovy` is
404, a search finds nothing), and v0.3.0 has no dovy-intellij.zip. The owner
stored the Marketplace token in the Mac Keychain item `dovy-jetbrains` on
22 Dec. Left, on the Mac (cloud sessions cannot create releases):
`gh release create v0.4.0` (version already bumped), which publishes the
VS Code extension through release.yml; then `editors/release-intellij.sh
v0.4.0` from a worktree of the tag. The Marketplace may require the plugin's
first version to be uploaded by hand on plugins.jetbrains.com before a token
can publish; if the script's publish step is refused, upload
`dovy-intellij.zip` there once. Then check
`https://plugins.jetbrains.com/api/plugins/intellij/dev.dovy`.

### Package signing key

"Nassim MOUALEK (Dovy package signing) <nmoualek@dovy.cc>", RSA 4096,
never expires, fingerprint `084C8F6E0AFD84AE9CBA90A17DEFE47F41917DD5`
(also hard-coded in `site/apt.sh` and the download page).

- Private key: only on the owner's Mac, keyring `~/.dovy-signing/gnupg/` and
  `~/.dovy-signing/dovy-packages-secret.asc` (mode 600), and in the
  `GPG_PRIVATE_KEY` Actions secret of `nassimus26/dovy-packages`. Never copy
  it anywhere else: no repo, no project file, no cloud container.
- Public key and revocation certificate: `~/dovy-keys/` on the Mac; the
  public key is also served at `https://nassimus26.github.io/dovy-packages/dovy.gpg`
  and `dovy.asc`.
- Replacing the key means every apt and dnf user must fetch the new public
  key, and `site/apt.sh` and the docs must get the new fingerprint.

### Security review lane (26 Dec), roadmap Phase 7 "Stable APIs; security review"

- Method: feed damaged input to each reader (`run/damaged_input`, a few
  hundred ways each at every run; a longer run in release finds more), then
  read the code for sizes taken from the input, unchecked calls and state
  that a peer can grow. Every std function that turns outside bytes into a
  list must reserve no more than the bytes can give.
- `List.__appendBytes` and `__appendWords` need room reserved first; the
  runtime now ends the program (`a list written past its room`) instead of
  overwriting the next block. `__string` takes bytes nobody checked: use
  `decodeUtf8` for bytes from outside.
- A recursive reader counts its depth (`DEEPEST`), and a decompressor takes a
  `limit`: keep both for a new format.
- Anyone can write a QUIC Initial packet (its keys come from the packet), so
  whatever `QuicConnection.frames` does before the handshake is over is done
  for a stranger. `run/quic_hostile` forges such packets.
- A server's writes go through `Connection.write`, which times each 64 KiB: a
  new way to answer must use it.
- 27 December: a text read (`File.read`, `readLine`, `readAt`, the standard
  input) of bytes that each look like the start of a character wrote past its
  buffer, as far as the file went. A first reading of `fs.rs` had missed it.
  `text_end` now ends every such loop within three bytes; the same loop of
  `process.rs` ended the program. Releases before this one have the fault.
- 27 December, a memory-safety fault in the runtime that needs no input from
  outside: a fiber preempted inside an epoch (`__epochEnter`, which every
  operation of `ConcurrentMap`, the skip lists, `ConcurrentQueue`, `SpscQueue`
  and `WorkStealingDeque` goes through) could go on on another carrier. It then
  left an epoch on a slot it had not entered, and the blocks it still read could
  be freed. The poll now does not yield inside an epoch (`epoch::inside`), and
  `run/epoch_preempt` shows the fault without it. Releases before this one have
  the fault. The rule for new code: nothing inside an epoch may park the fiber
  (no lock, no call to the user's code), and any new way to move a running fiber
  must ask `epoch::inside` first.
- 27 December, sockets (`fiber.rs`, `net.rs`): an operation holds a `Waits`,
  which counts it on its descriptor and remembers the readiness it has seen;
  `close` marks the socket, then waits in `unused_fd` for those under way. A
  new operation takes its descriptor from `fd_of` and drops the `Waits` before
  it closes the socket itself, or `unused_fd` waits for ever.
  A loop over a program that connects uses up the Mac's 16,384 ports (30 s
  each): `connect` then fails, and a program that waits for a client hangs.
- The runtime was read to its end. Not built on a Windows machine: CI does.
- A connection is never closed on bytes unread: it is reset, and Windows drops
  what the other side had not read yet. The HTTP server reads on for 2 seconds
  at most (`Connection.drain`); a test's own server must read the request too.
  `fs.rs` and `process.rs` were read, Windows included: a new way to start a program
  there goes through `spawn`, which looks for it (`found`) and quotes for `cmd.exe`.
  Stable APIs (17.9): a test in `crates/dovy_cli/src/api.rs`
  compares `std/` with `crates/dovy_cli/tests/stable-api.txt`; when it fails,
  keep the old API or bless with `DOVY_BLESS=1` and note why in
  spec/decisions.md. A new API that is not settled takes
  `@Experimental("feature")`. Read through and
  sound: `crypto.rs`, the byte entry points of `lib.rs`, TLS 1.2 and 1.3,
  the unchecked loads of `std/tensor` and `std/ml`.

Embedded (23.8), row at 91%. Where a program's blocks come from:
`crates/dovy_runtime_web/src/blocks.rs` (`@Allocate` and `@Deallocate`, or
`pools` of dovy.toml). `dovy_cli`'s `board.rs` links it in with `--wrap` only
for a program that has either; the runtime allocates objects through
`blocks::`, and stacks and its own records through `heap::`. Files: `crates/dovy_cli/src/board.rs` (chips and the
linker's script), `crates/dovy_runtime_web/src/board.rs` (start, clock,
console, 64-bit atomics), `is_board` in the LLVM backend. The tests need
`rustup target add thumbv7em-none-eabi` (and `thumbv6m-none-eabi`,
`thumbv7m-none-eabi`, `thumbv8m.main-none-eabi`,
`riscv32imac-unknown-none-elf`),
`DOVY_RUNTIME_TARGETS` with the same five, separated by commas, `ld.lld`, `qemu-system-arm` and
`qemu-system-riscv32`;
without them they are skipped, unless `DOVY_BOARD_REQUIRED` is set. Neither
ci.yml nor release.yml carries the target: run the tests with a probe on
linux-x64 after a change there. Fibers switch in `dovy_board_switch`, called
by `others`, the scheduler. `std/board` has registers and interrupt lines
(`dovy_board_line`, the one handler). `tests/board/serial.dovy`, with tasks, the clock and a
serial log, takes 15.8 KB, under the 16 KB of the target, and a blinking light
8.6 KB (the test `a_small_program_stays_small` holds both, with 182 bytes to
spare for the first). What a release does for size, all in the Rust compiler:
`small` in the LLVM backend (`minsize`, counting by calls, `dovy.trap`,
registers as plain loads and stores), `opt::entry_polls`, no lambda inlined by
force, `dovy_runtime_web`'s `memory.rs` (functions with C's names call `copy`
and `fill`, never each other: LLVM would make them call themselves), and the
interrupt table in sixteens, as many as the chip's `lines`. `nm --size-sort`
of the program shows what is left. The profile, the chip and the stacks come from `dovy.toml` (`board::of`, `Board` in
the manifest), and so does the heap's size. What only a system has is refused
in `chip_lacks` (`main.rs`), from `reach::of_a_system`. An
`@Interrupt(n)` function is exported as `dovy_board_irq_n`, which replaces the
weak symbol of the vector table. `dovy bind svd` is `svd.rs` and
`compiler/src/driver/svd.dovy`, which write the same text (`tests/svd.rs`, and
`dovyc_binds_a_chip_as_dovy_does`). `runtime = "freestanding"`
(`facts::bare_main`, `dovy_board_bare`, the `__wrap_` functions of
`dovy_runtime_web`'s `board.rs`) has no heap and no tasks: a light takes 1.3 KB.
The text of a failure is made in 512 static bytes there (`brief.rs`, tested by
`dovy_cli`'s `tests/brief.rs`; the proof's list is `brief` in `effects.rs` and
`BRIEF` in `effects.dovy`). `cortex.rs` and `riscv.rs` hold what depends on
the processor, and `cfg(cortex)` of `dovy_runtime_web/build.rs` tells the
Cortex-M apart. `dovy run` and `dovy test`
start a chip's program with `board::runner`; `probe-rs` was never tried. Next:
a real board.

The ESP32-C3 is `riscv32imc-none`: `esp32c3.rs` has its system timer and its
interrupt matrix, `sifive.rs` those of the other RISC-V, and `riscv.rs` what
they share; `target_feature = "a"` chooses. Its flash is laid out apart in
`script` of `crates/dovy_cli/src/board.rs`: the two words that make the ROM
start it, the code at `0x4200_0000`, the constants read at `0x3c00_0000`, and
the addresses of the flash itself from 0. `a_program_runs_on_an_esp32c3` builds
it, and runs it when `DOVY_ESP_QEMU` names Espressif's `qemu-system-riscv32`
(github.com/espressif/qemu, releases), with
`DOVY_RUNTIME_TARGETS=riscv32imc-unknown-none-elf` among the others.

### Replacement carriers (27 Dec), spec 11.11, 15.8

`fiber.rs`, "replacement carriers": a carrier inside a foreign call, or whose
fiber parked in a callback, is *away* (`away`); its fibers that can move go
to `stand_in`'s choice, at most 64 `SPARES`. The ticker finds the long calls
(`look_at_call`: the same `ffi_since` at two looks), so `ffi_enter` does
nothing for it. A carrier with `ffi_depth > 0` runs only fibers that cannot
move (`pop_staying`). `RUNNING` counts the pool and the pinned workers,
`SPARES_RUNNING` the replacements: the deadlock check needs both at zero.
Any new loop over carriers uses `carriers()` or `every_worker()`, not
`0..STARTED`. Not covered: the dedicated Python thread, simulations.
A fiber that cannot move (`main`) and is ready behind a long call keeps the
ticker at one look every 2 ms until the call returns, as before.
Seen on unchanged main too: `run/runtime_stats` prints `cpu time: false` on
Windows in about 4 runs of 10 (its clock moves by 15.6 ms), and `run/scopes`
fails about half the time on GitHub's Arm Macs (3 ticks of 5 ms in 30 ms).

### homebrew-core

`dovy` is free in homebrew-core, but Homebrew's audit rejects repositories
under 30 days old (eligible from 2027-01-05) and, for a self-submitted
project, under 90 forks, 90 watchers or 225 stars. Revisit then.

## Working tips that cost time to learn

- The cloud container has 4 cores and 15 GB, no faster than a GitHub
  runner. The whole conformance suite in debug takes hours. Build a release
  `dovy`, compile each program once with `dovy build -o`, and run the binaries
  in parallel.
- The std is embedded in the `dovy` binary: rebuild `dovy` after changing `std/`.
- The repository is a workspace with ONE `dovy.lock`, at its root (spec 12.6, since 16 Dec): rebuild `dovy` after pulling, and never commit a `dovy.lock` beside a member (`db/*`, `stream/*`, `cache/*`, `packages/*`, ...); a `dovy` built before that still writes them, and `committed_lock_files_name_local_packages_by_relative_paths` (build.rs) refuses them. After changing a member's dependencies, commit the root `dovy.lock` that the next build rewrites.
- The `db` group needs librdkafka to build and test (`apt-get install -y librdkafka-dev`), since `db/replicate-stream`. A module's new dependency on another module is declared in `MODULE_DEPENDENCIES` / `MODULE_TEST_DEPENDENCIES` (build.rs) and in docs/03-building-by-module.md, in the same commit.
- Background jobs in the container can be killed when it restarts. Check that
  each log ends with a result.
- Windows-only failures: probe on the runner (`ci.yml` input `probe`) rather
  than guess. Wine does not reproduce scheduler or socket timing.
- Dovy gotchas found by lanes are collected in `docs/ai/dovy-essentials.md`.
  Add new ones there.
- dovyc's version is ONE constant, `TOOLCHAIN_VERSION` in
  `compiler/src/driver/bill.dovy` (`dovyc lsp`'s `serverInfo` and cbuild's
  `BUILDER` cache key read it). Bump it with the workspace `version` in
  Cargo.toml; `dovyc_version_is_the_workspace_version` (selfhost_unit)
  fails otherwise. Fixed 19 Dec with the stale 0.2.0, the missing
  `crypto.bcrypt` in `driver/stdlib.dovy`, and selfhost.rs's
  `whole_projects`, which copies a project with a `../dovy/...` path
  dependency (tutorial 14's `hotel`) next to a `dovy` link in its temp dir
  as tutorials.rs does (no link in the repo).

### Opaque conditions (32.7), 27 Dec 2026

- Built in both compilers: `check/opaque.rs`, and `hir/opaque.dovy` with
  `check/opaque.dovy`. Programs: `opaque_*` in `run` and `errors`. To compare
  the two compilers on them, build `dovyc` and run `check` and `check --facts`
  with both; `DOVY_LOWER_ONLY=opaque_` limits `selfhost_lower`.
- Left: `xs is Sorted` inside a clause, a predicate on an `inout` parameter,
  and the arm `Sorted ->`.

### Two rare failures of the test machines, 27 Dec 2026

- `db/replicate-stream`, "Invalid transaction state transition": `packages/kafka`
  made each transactional call of librdkafka in 1 ms steps. When the first step
  of a resumed commit ran out of time, librdkafka forgot the commit, took its
  answer for an abort and stopped. Seen in a C program with librdkafka 2.0.2 on
  one busy core; the code is the same up to 2.10. Each call is now made once,
  with all its time. To confirm: repeat `dovy test -p dovydb_replicate_stream`
  on Linux. Read in the source too (`rd_kafka_txn_endtxn_complete` tells a
  commit from an abort by the name of the call under way, which a first step
  that runs out of time clears); the newest librdkafka does the same. A commit
  that runs out of time in one call keeps its name, so its late answer is
  harmless. `packages/kafka` tests both with `MockCluster.delay`.
- `the_dovy_compiler_checks_incrementally_as_from_scratch`, a memory fault with
  no message, once, on x86-64: the flight recorder's look at the stack
  (`crates/dovy_runtime/src/walk.rs`) read outside it when the frame register
  held -16 or -8, which code without frame pointers may leave there. It could
  stop any program that computes for a while. Tested by `walk.rs` of `dovy_cli`.
  The fault of that run left no address, so that it was this one is likely, not
  proved: if it comes back, look at the address first. Ruled out by reading: the
  incremental check (one fiber, no task, no `unsafe`), the change from plain to
  atomic counts, the stacks given back, the allocator while allocations are
  sampled.
- **Tools for AI agents** (24.5): package `packages/mcp` (`tools.dovy`: what is
  offered, no protocol; `lib.dovy`: the protocol, HTTP and stdio). Not
  published. It was checked with the official Python client, revisions
  2026-07-28 and 2025-11-25, on both transports. It compiles with 0.5.4,
  where reflection leaves out wrapped methods (`@Auth`, `@Transactional`);
  repaired after it (`reflected_methods`, `reflectedMethods`,
  `run/reflect_wrapped`). Reflection does not give a parameter's constraints
  or its default, so the first are missing from a tool's schema and the
  second is refused. A parameter that can hold a `Principal` or a `Request`,
  and `@Allow`, `@Body`, `@Validated` and `@RequestHeader`, are refused too:
  `the_mcp_package_refuses_what_an_agent_must_not_give`.
- **Dovy-Flow** (`packages/flow` = `dovyflow`, `packages/flow-web` =
  `dovyflow_web`; the sample program is `db/examples/flows`). Jobs were there;
  flows of steps, history, past dates, restart, shared limits and the web pages
  are new. One fiber owns the database and the steps speak to it through a
  channel; every change of a run first raises its `turns`, and a step is taken
  by compare-and-set on its `fence`. `db/flow-check/flow_kill.py` kills workers
  and the database at random and counts what was saved: run it on PostgreSQL,
  MySQL, SQLite and Dovy-DB after any change to `flow_store` or `flow_runner`.
  Each item of a list costs about 1.3 ms on PostgreSQL; most of it is taking
  the step, where the planner prefers the index on `(state, due)` to the key.
  Publish `dovyflow`, then `dovyflow_web`, then `jobs` 0.2.0. Runs
  also start from files, rows, other flows and events (`watching.dovy`: how far
  a look got is saved with the runs it starts), a step can wait for a person,
  and a step can be a program (`program.dovy`). `flow_cut.py`, as root, gives
  each worker a network of its own, cuts it off and sets its clock wrong; the
  database's clock is the one that counts, equal between machines to a few
  milliseconds. Not done: ready-made operators.

### Dovy-UI: Firefox, drags, memory, what needs a device (31 Dec 2026)

- Branch `lane9-ui-finish`; the report is `LANE9-README.md`, the checks for a
  Mac, phones and Windows are `ui/CHECK-ON-DEVICES.md`. 5.5 is at 98%.
- **Firefox**: `DOVY_FIREFOX` names the browser, driven over WebDriver BiDi by
  `tests/web/page.mjs`; `DOVY_WEB_REQUIRED=1` makes a missing browser a
  failure. A WebGPU canvas must have the browser's preferred format: Firefox's
  process dies on another. WebGPU needs a display (`xvfb-run`), not headless.
- **Wine** aborts when `TMPDIR` is set (`env -u TMPDIR`). Under it a child
  window gets no DXGI swapchain, so an embedded view reads its frames back.
- **The Windows shell's fiber is pinned** to its thread: Win32 windows and OLE
  belong to the thread that made them, and a fiber that moved lost messages.
- **One Direct3D 12 device a process** (`common` in `ui/d3d12/src/gpu.dovy`):
  a second one beside an open window hung Wine about once in four runs on a
  busy machine (its OpenGL start-up and Mesa's swapchain thread wait for each
  other in libxcb).
- **Drags out**: `ui/shell-linux/src/dragout.dovy` (X11), `wldrop.dovy`
  (Wayland), `ui/shell-windows/src/dnd.dovy` (OLE). On Wayland, `accept` must
  be flushed before the button goes up.
- **Code order**: `reach` lays functions out depth first from `main`, and the
  ELF trace table has relative addresses, so that neither is touched at start.
  Both compilers do it; `selfhost_llvm` compares them byte for byte.
- **MSVC-linked programs from Linux** need the SDK's and the CRT's import
  libraries (`DOVY_SYSROOT_WINDOWS_X64`); a patch reaches data through
  `__imp_` pointers (`hot.rs`).
- **Memory** is measured by `ui/targets/run.py` on a quiet machine with X11.
- The CI job `ui` and the Firefox step have not run on GitHub yet.
