# The runtime's scheduler lock under Dovy-Stream load, 2026-12-20

Machine: x86_64 Linux, 4 cores, shared cloud machine. Three `dovy-stream` nodes (release build with the runtime of 2026-12-20) producing 4,000,000 records of 100 B with acks=all (Kafka 4.4.0's `kafka-producer-perf-test.sh`, 435,000 records/s), `DOVY_RUNTIME_STATS=1`. The figures are those of node 2 for the whole run, about 15 s.

## Contention is low

| | |
|---|---|
| `LOCK` taken | 603,704 times, held 215 ms in all |
| Taken after spinning failed (`lock waits`) | 362 times, 130 ms |
| Holds over 100 µs | 82, 38 ms; the longest 4.6 ms |

The sites taking it most (`fiber.rs` lines of that build): `shield` (entering and leaving a dying object's `close()`, 147,218), `dovy_rt_catch_leave` (96,210), `task_end_wait` (66,809), the idle wait of a carrier (46,250), the spin's re-check (35,132), `fd_of` (34,157), `ready` (29,938). Each is a short hold taken with one compare-and-swap; together they cost about 30 ms of processor time in the run (0.2% of a core). Fast paths for `shield` and `catch_leave` would save that much at most.

## What the futex trace counted as lock wake-ups

The futex trace of the same day (`2026-12-20-stream-wakeups-linux-x64.md`) counted 40,600 `__lll_lock_wake` calls from `unlock` in 8 s on three nodes. Only 362 waits per node came from `lock()`'s slow path, so most of them are threads woken from a condition variable that waits on `LOCK` (an idle carrier in `park_locked`, an I/O thread in `io_main`). Such a thread takes `LOCK` again inside `pthread_cond_wait`, finds it held, and sleeps in the kernel until the holder lets go. That costs about two system calls and a switch each, some 3 to 5% of a core per node under this load.

## What would remove it

Idle carriers and I/O threads waiting on a lock of their own rather than on `LOCK`. A carrier would publish that it sleeps, re-check its queue, and wait on its own condition variable, and wakers would signal it without `LOCK`. That replaces the scheduler's lost-wake-up protocol (`idle`, `wake`, `signal_later`), which the numeric programs of `bench/ai` depend on (see `2026-12-19-stream-scheduler-linux-x64.md`). The gain, a few percent of a core per node, is below what this shared machine can show. So it is left for a quiet machine, where it can be measured against `bench/ai` too.
