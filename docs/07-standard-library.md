# The standard library

Dovy ships with a large standard library, so a service, a command-line tool or a model needs few dependencies. Everything below compiles today and comes with the `dovy` command: an import is all it takes. The prelude (`List`, `Map`, `Set`, `String`, `Result`, `Duration`, `Task`, `Channel`, `print`...) needs no import at all.

```kotlin dovy preview
import dovy.format.json
import dovy.http.{Request, Response}
import dovy.collections.{Deque, SortedMap}
```

## Data and text

| Package | What it gives |
|---|---|
| `collections` | Deque, sorted maps and sets, priority queues, tries, bit sets, multimaps, persistent collections, LRU caches, sketches. How they fit together, the trait tree and which to choose: the [collections guide](04-collections.md) |
| `json`, `yaml`, `toml`, `xml`, `csv` | Reading and writing, and decoding into your own types |
| `encoding` | Binary readers and writers, DER |
| `math` | Big integers, decimals, automatic differentiation (`math.diff`) |
| `time` | Instants, dates and times, time zones (the tz database is built in) |
| `i18n` | Locales for dates, from the Unicode CLDR; the program's messages by language, and the locale in context |
| `validation` | `@Length`, `@Range` and friends, checked when values are made, assigned and decoded |

## Concurrency and systems

| Package | What it gives |
|---|---|
| `sync` | Atomics and lock-free collections: concurrent maps, queues, sets, skip lists, work-stealing deques ([thread-safe collections](22-thread-safe-collections.md)) |
| `fs` | Files and directories (`fs.removeAll(path)` deletes a directory with all it holds, without following links), symbolic links and permission bits, the standard streams |
| `os` | The environment, arguments and processors; other programs run to their end (`os.run`) or started and driven through pipes while they run (`os.start`); the request to end, so a server stops in order (`os.awaitShutdown`, `os.shutdownAsked`); `SIGHUP` and the user signals as events (`os.signals(Signal.Hangup).next()`) |
| `compress`, `archive` | gzip, Zstandard and Brotli in memory; zip archives read (from memory or a file, entry by entry) and written (`compress.zip`); tar archives read, written and unpacked safely, with no external program |
| `memory` | Memory budgets |
| `schedule` | Cron expressions and scheduled jobs |
| `resilience` | Retries, circuit breakers, rate limits, bulkheads |
| `cache` | In-process caches with expiry |
| `cluster` | Remote calls between nodes, placement, sharding, consensus, and a simulator to test them |

## Network and services

| Package | What it gives |
|---|---|
| `net` | TCP, UDP, DNS (with DNSSEC), TLS 1.2 and 1.3, QUIC |
| `http` | Client and server for HTTP/1.1, HTTP/2 and HTTP/3, WebSockets, server-sent events; the client follows `HTTPS_PROXY`, `HTTP_PROXY` and `NO_PROXY` |
| `web` | Controllers (`@Controller`, `@Get`, `@Post`), routing, request decoding |
| `grpc`, `graphql` | gRPC services from `.proto` files, GraphQL schemas and resolvers |
| `sql`, `data` | Checked SQL, and `@Repository` traits with derived queries |
| `objectstore` | S3-compatible object storage |
| `events` | Typed events within a program |
| `config` | Configuration from files and the environment |
| `crypto` | Hashes, ciphers, signatures, post-quantum ML-KEM and ML-DSA, X.509, key stores (on AWS-LC) |

## Observability

| Package | What it gives |
|---|---|
| `log` | Structured logging |
| `metrics` | Counters, gauges, histograms, `@Timed` |
| `trace`, `otel` | Traces, and export to OpenTelemetry |
| `diagnostics` | Lets `dovy monitor` and `dovy profile` read the program from another machine |

## AI and numbers

| Package | What it gives |
|---|---|
| `tensor` | `Tensor<T>` on the CPU, f16 and bf16, NumPy `.npy` files |
| `ml` | Layers, losses, optimizers, convolution and attention, data-parallel training (under development) |
| `image` | PNG and baseline JPEG read, PNG written, crops, conversions and resizing, images to tensors and back |
| `audio` | WAV and FLAC read and written, resampling, the short-time Fourier transform and mel spectrograms |
| `video` | Frames, sound and file facts read through ffmpeg, frames written to a video |
| `python` | Calling Python libraries, with a pinned interpreter |
| `compat.py` | Python's semantics where a migrated program needs them |

The guides show these packages at work: [concurrency](09-concurrency.md), [web services](10-web-services.md), [application services](11-application-services.md), [data](12-data-and-repositories.md), [AI and numbers](13-ai-and-numbers.md) and [security](17-security.md). The [tutorials](../tutorials/README.md) use many of them too, and [chapter 17 of the specification](../spec/17-standard-library.md) describes them in full.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
