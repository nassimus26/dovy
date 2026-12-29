# 33. Short versions

## Intro

Five tools that show what your program costs, catch the use of a finished object, find a race between a test and an action, replay a failure, and check that a new version of a package breaks nobody. `@NoCopy`, `copy()`, `@Live`, `dovy check --costs`, the `check-then-act` warning, `dovy check --compatibility` for signatures, annotations and waiting, and recorded runs work today; the rest is designed and not built yet.

## 33.1

`dovy check --costs NAME` lists what a function does that its text does not show: a hidden copy, an allocation, a lock, a check. The answer is the same in every build mode.

## What is a cost

The report looks for these:

- **Memory:** an allocation, a copy of a buffer, a value boxed as `any Trait` or `dyn`.
- **Waiting:** a lock taken, or a point where the fiber may park.
- **Calls and checks:** a call decided at run time, a bounds or overflow check, a transfer to a device.

Plain assignments, small copies and direct calls are never listed.

## How each cost is qualified

Each line says **when** the cost is paid and **how much** it is.

{table}

Here `backup` still holds the list, so adding to `data` copies it first:

{example}

## `@NoCopy`

Write `@NoCopy` on a function to have the compiler refuse any hidden copy of a buffer in it, or in anything it calls.

{example}

- A copy you write yourself, `xs.copy()`, is still allowed.
- A buffer that grows is an allocation, not a copy: use `@NoAlloc` to refuse it.
- The caller hands over a list that nothing else holds. If it is shared, the copy is made before the call.

## 33.2

The author of a type marks with `@Live` the methods that need an object still in use. Calling one after the object was certainly closed is then a compile error.

{example}

- Reading a field, comparing, or closing again stays allowed.
- If the object is closed on some paths only, you get a warning instead of an error.
- Code that uses the type has nothing to write. Files, sockets and HTTP streams of the standard library are marked already.

## 33.3

Testing a shared object and then changing it takes two steps, and another fiber can act between them. The compiler warns about it.

{example}

**How to fix it:** do both in one method of the class, hold the lock with `locked(account, account) { ... }`, or use an operation that does both at once, such as `putIfAbsent` or `pop`.

## 33.4

Record a run that fails, then replay it as often as you like, under the debugger. Your code does not change, and a run that is not recorded costs nothing extra.

{example}

| | What happens |
|---|---|
| **Recorded** | The program's inputs, and the order in which fibers lock, send, receive and wait |
| **Replayed** | The same order, with the recorded inputs: no file is written and no connection is made |
| **Not supported** | The replay stops there and names the operation; it never guesses |

- `dovy replay --until N` stops at operation N, so you can look at the program just before the failure.
- `--record-limit SIZE` stops the recording at that size.
- Settings marked `@Hidden` are not in the recording, options of the command line included. `dovy replay --secrets FILE` gives them back, one `NAME=value` on each line.
- **Keep a recording private.** It can still hold passwords or other data the program read. `--record-key my.key` encrypts it, and makes the key the first time; give `dovy replay` the same option.

## 33.5

`dovy check --compatibility TAG` compares your package with an earlier version and tells you whether the next one must be a major version.

{example}

{example}

{example}

Each difference gets one of three verdicts:

- **Compatible:** everything callers did before still works.
- **Breaking:** a call that was accepted can now be refused. `dovy release` then asks for the matching version.
- **Not decided:** the tool cannot tell. It counts as breaking unless you name the declaration with `--compatible NAME`.

It compares signatures, the annotations that promise something, and which functions wait or take a lock. It does not see that a function now computes something else.

## 33.6

Some checks were considered and left out, because they would make every program harder to write or give an answer that changes from one compiler to another.

## 33.7

None of these tools adds anything to a program that does not use them.
