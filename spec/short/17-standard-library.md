# 17. Short versions

## Intro

What comes with Dovy: collections, text, dates, files, network, databases, cryptography, logs and more, with nothing to install.

## 17.1

- **Ready for services.** A web service with a database, JSON and logs needs no other package.
- **One way to do it.** One HTTP client, one JSON library, one way to test.
- **No callbacks.** A function that waits lets the other fibers run.

## 17.2

| Module | For |
|---|---|
| `collections`, `text`, `math`, `time` | Everyday work |
| `fs`, `io`, `os` | Files, streams and other programs |
| `http`, `web`, `json` | Web clients and services |
| `sql` | Databases |
| `crypto` | Encryption, signatures, passwords |
| `log`, `metrics`, `trace` | Seeing what a program does |
| `tensor`, `gpu`, `ml` | Scientific computing and AI |

The basics, such as `String`, `List`, `Map`, `Result` and `print`, need no import.

## 17.3

| Type | For |
|---|---|
| `List<T>` | A sequence, the usual choice |
| `Map<K, V>`, `Set<T>` | Look up by key; they keep the order of insertion |
| `SortedMap`, `SortedSet` | Keys kept in order |
| `Deque`, `PriorityQueue` | Queues |
| `ConcurrentMap` and the like | Data changed by many fibers |
| `Seq<T>` | Elements made one at a time |

[Chapter 28](28-collections-and-streams.md) describes each one.

## 17.4

| You want | Write |
|---|---|
| Clean or change it | `trim()`, `upper()`, `lower()`, `replace(a, b)` |
| Cut it | `split(",")`, `lines()`, `take(n)`, `drop(n)` |
| Search it | `contains(x)`, `startsWith(x)`, `find(x)` |
| Read a number | `toInt()`, `toFloat()` |
| Match a pattern | `matches(regex)` |

There is no `length`: say `byteCount`, `charCount()` or `graphemeCount()` ([2.3](02-types.md)).

## 17.5

{example}

- Each request runs on its own fiber, with ordinary code.
- A handler returns a `Response` or a `Result<Response>`. An error becomes a 500, and the server goes on.
- The values of a query are always sent apart from its text, so an SQL injection does not compile.
- `req.json<T>()` reads the body and checks it.

## 17.6

{table}

They are different types, so you cannot mix a local time and an instant by accident. Use operators: `deadline - Instant.now() > 5s`.

## 17.7

{example}

A log is a message with named fields: readable text while you develop, JSON in production. `trace.span("name") { ... }` measures how long a block takes.

## 17.8

Most of the library is written in Dovy, so it behaves the same everywhere. Cryptography uses a proven library built into your program.

## Cryptography

Dovy uses a proven library instead of writing its own algorithms.

| For | Algorithms |
|---|---|
| Digests | SHA-256, SHA-512, SHA-3 |
| Encryption | AES-GCM, ChaCha20-Poly1305 |
| Signatures | Ed25519, ECDSA, RSA-PSS |
| Protection against quantum computers | ML-KEM, ML-DSA |

## 17.9

An API with no mark is stable: it changes only with a new edition of the language. Some packages may still change in a minor version: `tensor`, `gpu`, `ml`, `learn`, `cluster`, `data`, `video`, `audio` and the ones that connect to other languages.

## 17.10

For a database or a cache, `fs.File` gives exact control over the disk:

| Write | Effect |
|---|---|
| `file.readAt(...)`, `file.writeAt(...)` | Read or write at a position, from many fibers at once |
| `file.sync()` | Wait until the data is really on the disk |
| `fs.syncDir(path)` | Make a new or renamed file durable |

## 17.11

Reading a certificate or a key does not mean trusting it: the two are separate steps, with separate types.

{example}

`Certificate.parse` reads any well-formed certificate, even expired. Check it before you trust it.

## 17.12

`os.run` starts a program, waits for its end, and gives you what it printed:

{example}

Give a `timeout` to stop it if it takes too long, `dir` for its folder, and `env` to change its environment.

## Programs that keep running

`os.start` gives you a `Process` at once. You can write to it, read its output as it comes, wait for it, or stop it.

{example}

## Ending in order

When the system asks your program to stop, finish the current work before leaving:

{example}

`os.awaitShutdown()` waits for that request, whether it is Ctrl-C or the server's own signal.

## Signals as events

Listen to a signal without stopping, for instance to read the configuration again:

{example}

## 17.13

`archive` reads and writes tar files, and `compress` handles gzip, zstd, brotli and zip. For a file from outside, give a `limit`: a small archive can unpack to something huge.

## Zip archives

{example}

`unzip(bytes)` reads a small archive at once. `ZipReader.open(path)` reads a large one entry by entry. `unpackZip` never writes outside the folder you give.

## 17.14

`image` reads and writes PNG and JPEG files, `audio` reads and writes sound, and `video` uses the `ffmpeg` program.

{example}
