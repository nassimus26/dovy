# Dovy-Stream: thread wake-ups and syncs, 2026-12-20

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel Xeon @ 2.30GHz). Raw output in `bench/stream/raw/dovy-{1,3}-ticker-{before,after}-*.txt`, summary in `2026-12-20-stream-wakeups-linux-x64.json`.

## Where the wake-ups come from

A trace of every `futex` call of three nodes producing 100 B records with acks=all (perf, 8 s, after the copy changes of the same day) counted 241,000 calls. By the runtime function that made them:

| Calls | Where |
|---|---|
| 70,600 | carriers going to sleep with nothing to run (`park_locked`) |
| 49,100 | waking a sleeping thread after `LOCK` is released (`unlock`) |
| 40,600 | releasing `LOCK` while another thread waits for it (`unlock`) |
| 26,900 | the preemption ticker sleeping and being woken (`ticker`) |
| 13,200 | I/O threads waiting for the next call (`io_main`), about one per sync |
| 11,600 | the socket poller waking carriers (`poller_main`) |

Most of it is carriers that run out of work and sleep, then are woken for the next request. Spinning longer before sleeping trades that for processor time, the balance the scheduler change of 19 December set. Next is the global scheduler lock.

## The change

While every queue is empty the ticker sleeps until a fiber is made ready. Then the carrier that queues it takes `LOCK` and wakes it. Under load the queues empty and fill all the time. Now, for 100 ms after its queues were last busy, the ticker keeps ticking every 2 ms and needs no waking (`TICKER_LINGER`). Futex calls of the ticker: 26,900 to 21,200. All calls: 241,000 to 216,000.

| Case (median of three) | 3 nodes before | 3 nodes after | 1 node before | 1 node after |
|---|---|---|---|---|
| Produce 100 B, acks=all (records/s) | 468,274 | 451,569 | 650,195 | 632,911 |
| Produce 1 KiB, acks=all (records/s) | 48,952 | 48,695 | 90,777 | 82,617 |
| Produce 100 B, acks=1 (records/s) | 378,644 | 421,763 | 739,919 | 650,618 |
| Consume 100 B (records/s) | 1,953,125 | 1,782,531 | 1,054,296 | 1,182,033 |

The rates are within this machine's run-to-run spread: the change saves wake-ups, not throughput.

## Syncs

The Raft logs of all groups of a node share one file, and the Raft loop syncs it once per round for every group that needs it. Proposals that arrive during a sync share the next round. So the syncs are already batched: about 245 a second per node in this run, 1.8 ms each on average (`perf trace`). The loop spends about 40% of its time waiting for them. Batching cannot remove that; pipelining can. The next round's appends and messages would go ahead while the sync runs, and replies and commits that depend on it would wait for its end. That changes where the loop applies Raft's rule that an entry is kept before it is acknowledged, so it is left for a change of its own.
