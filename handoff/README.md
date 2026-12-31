# Where each lane stopped

State of 31 December 2026, 13:00 (Paris). All lanes were stopped at the owner's word. Each has a file here that is enough to go on from. `main` holds the code of 0.5.7, which is not released. The speed work is for the version after it and does not go into `main` without the owner's word.

**Start here:** [join.md](join.md). The branch `speed-next` (`47a3dec0c`) joins most finished speed work, but was not tested as a whole.

| Lane | Branch or commit | State | Next step |
|---|---|---|---|
| [Joining](join.md) | `speed-next`, `47a3dec0c` | Six lanes' parts joined; whole sum untested | Build, look at the error program `shared_channel`, run all suites, then join the rest |
| [Compiled code](compiled-code.md) | `compilers-after-057`, `b0503dffa` | Five commits, not in `speed-next` | Join: only `spec/decisions.md` conflicts |
| [Speed causes](speed-causes.md) | `53af10946` | Three commits joined; `f768a3397` finished but its suites not run; the last is a trial | Run the suites on `f768a3397`, join it, go on with index checks |
| [Runtime and library](runtime.md) | `424d75800` | Joined up to `657d6f916`; the fault its last commit notes is repaired in `speed-next` | Go on from `speed-next` |
| [Maps and text](maps-text.md) | `bbe78dc25` | Joined up to `7fe9cd484`; the last commit is a trial | Test counting in small maps |
| [zlib and numeric](zlib.md) | `after-057-zlib-numeric`, `0fcea5f60` | Finished, all joined | Full suites, together with the sum |
| [Web server](web-server.md) | `web-after-057`, `aaefdebd0` | Finished, all joined | The interpreter's suite |
| [Web server](web-server.md), builds at once | `build-at-once`, `d4e0733be` | A repair for 0.5.7 too, unfinished | Write its test, run the suites |
| [Dovy-DB, one-row writes](dovy-db.md) | `after-057-dovy-db-one-row-writes`, `b062b8ccf` | Three commits, not reviewed, not in `speed-next` | Review the scheduler part, then join: no conflict |
| [Test suites](test-suites.md) | tested `5e66db811` | No fault known; two later commits in `main` not run | Suites on the newest `main` |
| [Comparison with other languages](benchmark.md) | in `main` | Finished for 0.5.7 | Measure `speed-next` once it is tested |
| [Dovy-Flow](dovy-flow.md) | in `main`, and `379264fe6` | One commit left: crash tests for macOS and Windows | Take that commit and run them |

The lanes `lane1-numbers` to `lane6-modern-stream-ui` have branches of their own. None is in `speed-next`; [join.md](join.md) says where each conflicts with it.

## Rules for all

- A change of what the compiler writes goes into both compilers, `crates/` and `compiler/`, with a test.
- No safety check is removed to win time; one goes only when it is proved needless. Where Dovy is slower because it does more, note the cost and the gain.
- Benchmarks are honest: same algorithm, current compilers, no caching made for the test.
- Nothing is released, and `main`'s history is never rewritten.
- Commit messages carry `[skip ci]`.
