# Handoff: how this project is run, and where every lane stands

This file is for the next Claude account or session that picks the project
up. Read it together with [CLAUDE.md](CLAUDE.md). It sums up what earlier sessions
knew from outside the repository: the owner's standing rules, the lanes that
were running, what each one has left, and how the site and releases go out.
State as of 2026-12-14.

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
  Dovy-DB, Dovy-Cache and Dovy-Stream share it.
- **At most 6 lanes at once** (the token cost). Each lane is one session on
  its own branch, `claude/<topic>`.
- **Priority:** Phase 3, the compiler written in Dovy, comes before
  everything else. Phase 6 (cache and broker) waits for it.
- Cartocrypt is a separate product and not part of this repository.

## Where progress is recorded

- `spec/roadmap.md`, "Implementation status": the source of truth. It has
  one row per step, with a percentage and what is left. Overall on
  2026-12-14: about 48% (55.0 of 114.2 units). Phase 3 is at about 86%.
- `bench/results/HISTORY.md` and `bench/results/*.json|md` hold benchmark runs; see
  `bench/README.md`.
- `docs/ai/dovy-essentials.md`: the hand-written guide to the language for
  models, plus "write this, not that" gotchas. `site/llms.txt`,
  `site/llms-full.txt` and `.claude/skills/dovy/SKILL.md` are generated from
  it with `DOVY_BLESS=1 cargo test -p dovy_cli --test tutorials the_site_pages`.

## Lanes on 2026-12-14 and what each has left

Phase 3 is split by compiler stage. Each stage of `compiler/` (Dovy) is checked
against the Rust compiler by a selfhost test in `crates/dovy_cli/tests/selfhost*.rs`
that compares their dumps.

1. **Self-hosting and code generation** (`compiler/src/codegen`, `compiler/src/build.dovy`).
   Done: `dovyc build` compiles itself to a fixed point (gen1 = gen2 = gen3,
   about 9 s). It has a native x86-64 dev code generator with DWARF and
   `.eh_frame`, and LLVM for release builds. Its own build passes 356/356 dev
   conformance programs. Test: `selfhost_llvm`. Left: build speed (lowering takes 4.3 s
   of the 9, objects 2.5 s on one thread); native Arm64 and Windows; LLVM
   through its C API (it uses the `clang` program today); `dovyc build` still
   lacks type-check diagnostics, Python, profiles, `--explain`, and Windows
   outside a VS prompt.
2. **Type checking** (`compiler/src/check`, plus the language additions).
   The checker is ported; `selfhost` compares `bodies`, `evaluated` and
   problems. The language additions done on 2026-12-14 include labelled loops,
   constant patterns, `a?[i]`, float math and `**`, format specs `${x:spec}`,
   `x in c`, local functions, deferred `let`, and class patterns. Left: smaller
   gaps such as `show()` naming the dynamic class, `Mul<f64>.mul(v, 2.0)` call
   forms, and wrapping `mut fun`s. When the Rust MIR lowering changes, mirror it in
   `compiler/src/lower` and check with `compiler/tools/lower_compare.py`.
3. **MIR, then driver and tools** (`compiler/src/mir`, `compiler/src/lower`,
   `compiler/src/driver`, `compiler/src/query`). MIR is complete: lowering is
   identical across the whole repository. `dovyc fmt` is done (test
   `selfhost_fmt`). Left for Phase 3 step 5: `dovyc test` (port
   `crates/dovy_cli/src/test.rs` and `coverage.rs`), `dovy lsp`
   (`crates/dovy_cli/src/lsp`, 4.1k lines), pip environments and pinned
   interpreters, C dependencies from source, and queries after checking
   (MIR and codegen per function). Also noticed: path dependencies are
   locked with absolute paths, so a committed `dovy.lock` differs from one
   machine to another.
4. **CI and Windows** (this file's author). Done: CI is split. Pushes to lane
   branches run only linux-x64; main and manual runs run all 12 jobs. A manual run
   can take a `probe` input that runs one command on one runner (see
   `.github/workflows/ci.yml`). `DOVY_RUNTIME_STATS=1` prints scheduler counters
   when a program ends, including the places that take the scheduler's lock most.
   Fixed with those counters: Windows Dovy-DB cluster tests went from 1,900 s to
   about 155 s, because threads are now woken after the scheduler's lock is let
   go and preemption polls no longer take the lock. Refused loopback connections
   no longer take 2 s on Windows (`SIO_TCP_INITIAL_RTO`).
   Left:
   - 2 Dovy-DB tests still time out on windows-x64: membership ("a node that
     joins … a lost node's ranges are copied") stalls after node 2 is closed,
     and "a cluster grows from 3 nodes to 6" stalls after the joins. The next
     step is a probe that logs the cluster's view each second (a script in
     the CI lane's notes; it appends to `progress.txt` from inside the test).
   - Check the macOS jobs: macos-x64 needs up to 300 min.
   - A one-off leak report in `cluster_shard_moves` on one carrier in a
     release build. It did not reproduce in 600 local runs.
   - The cancellation check in `cancelled()` takes the scheduler's lock on
     every call. It could read a per-worker "next due" without the lock.
5. **Packaging and releases**: see the next sections. Left: v0.1.1 with
   `.deb` and `.rpm` packages, and the apt and dnf repositories.
6. **Language survey** (branch `claude/project-thread-8lc4ay`). The report is
   [docs/research/language-survey.md](docs/research/language-survey.md): Mk,
   Blood, Zig, Mojo, Odin, Jai, Vale, Roc, Koka, Austral, Hylo, Pony, Nim and
   others, why Mk/Blood/Zig beat C on the Levenshtein chart, and 15 ranked
   proposals with gain and cost. The accepted ones are rows of
   `spec/roadmap.md`, section "Ideas adopted from other languages".
   Done and merged: `min`/`max`/`clamp`, `String.byteAt`,
   `String.editDistance` (bit-parallel Myers/Hyyrö), conformance program
   `run/min_max_edit_distance`; `bench/general/levenshtein` in the nine
   languages plus Zig, and Zig is a column of `bench/compare.py` (zig 0.17.1
   from the `ziglang` wheel on PyPI: `pip download ziglang`, unzip, put
   `ziglang/zig` on PATH). Result 14 Dec: C 0.25 s, Rust 0.48, Go 0.63,
   Dovy 0.63 (2.5x C), Zig 0.94; cause and compiler fix in
   `bench/results/HISTORY.md` and a roadmap row.
   Next, in order: (a) Zig programs for the other 25 benchmarks, then a full
   `compare.py` run and README/site figures; (b) Mk and Blood columns: Mk
   needs LLVM 21 (the container has clang 18) and its signed installer
   script was refused by auto mode here, so build it on the owner's Mac or
   get clang 21 another way; Blood is pre-release research on LLVM 18;
   (c) the Levenshtein compiler fix (store-to-load forwarding across loop
   turns, bounds proofs); (d) `wrappingAdd`/`checkedAdd`/`saturatingAdd`
   are specified but "not compiled yet"; (e) the ranked proposals 5 to 13:
   `@NoAlloc`/`@NoSuspend` everywhere with `dovy check --effects`, error
   return traces, `@MustConsume`, `collections.Pool` with generational
   handles, wavefront SIMD kernels, SwissTable maps, `@Soa`, fix classes,
   build fingerprint.

## Deploying dovy.cc

- Pushing to main runs the `deploy-site` workflow, which uploads `site/`,
  `docs/`, `tutorials/`, `spec/` and the skill by FTP. Secrets
  `OVH_FTP_USER`, `OVH_FTP_PASSWORD`. Never print or commit them.
- The job often waits for hours behind CI on free runners. The fast path is
  `./deploy.sh` on the owner's Mac: a fresh clone of main into a temporary
  folder, `.deploy.env` copied from the Mac checkout, and the password in the
  Keychain item `dovy-deploy`. It takes under a minute. Cloud sessions reach
  the Mac through Remote Control.
- Hazard: `deploy.sh` mirrors with deletion. The Mac working folder has site
  work that isn't committed (`site/newsletter.php`, `site/videos/`, pages that
  embed the video). A deploy from main deletes those from dovy.cc, so after
  one, re-upload them add-only until they are committed.
- Site pages under `site/docs/` are generated from `docs/` with
  `DOVY_BLESS=1 cargo test -p dovy_cli --test tutorials`.

## Releases and packages

- GitHub Releases on this repository. Asset names carry no version
  (`dovy-<target>.tar.gz|.zip`, `dovy.vsix`, `dovy-intellij.zip`,
  `SHA256SUMS`, and from 0.1.1 the `.deb` and `.rpm`), so the links can use
  `releases/latest/download/<name>`. A release must not be a prerelease.
  `release.yml` builds them when a release is published. Cloud sessions
  cannot create releases (the API refuses), so they are created on the Mac
  with `gh release create`. The IntelliJ zip is built there too, with
  `editors/release-intellij.sh TAG`.
- The version is set in the workspace `Cargo.toml`,
  `crates/dovy_runtime/Cargo.toml` (which has its own lock),
  `editors/vscode/package*.json` and `editors/intellij/gradle.properties`.
- Homebrew tap: `nassimus26/homebrew-dovy`
  (`brew install nassimus26/dovy/dovy`). An hourly job renders the formula from
  `SHA256SUMS`.
- `nassimus26/dovy-packages` holds signed apt and dnf repositories on
  GitHub Pages, a Scoop bucket and winget manifests, all published hourly.
  Linux packages need glibc 2.35 or later.
- Package signing key: "Nassim MOUALEK (Dovy package signing)", fingerprint
  `084C8F6E0AFD84AE9CBA90A17DEFE47F41917DD5`. The private key is only on the
  Mac (`~/.dovy-signing/`) and in the `GPG_PRIVATE_KEY` secret of
  dovy-packages. Never copy it anywhere else.
- Install script: `site/install.sh`, served at `dovy.cc/install.sh`.
- homebrew-core (a plain `brew install dovy`) can be requested once the
  repository is old and popular enough. Revisit from January 2027.

## Working tips that cost time to learn

- The cloud container has 4 cores and 15 GB, no faster than a GitHub
  runner. The whole conformance suite in debug takes hours. Build a release
  `dovy`, compile each program once with `dovy build -o`, and run the binaries
  in parallel.
- The std is embedded in the `dovy` binary: rebuild `dovy` after changing `std/`.
- Background jobs in the container can be killed when it restarts. Check that
  each log ends with a result.
- Windows-only failures: probe on the runner (`ci.yml` input `probe`) rather
  than guess. Wine does not reproduce scheduler or socket timing.
- Dovy gotchas found by lanes are collected in `docs/ai/dovy-essentials.md`.
  Add new ones there.
