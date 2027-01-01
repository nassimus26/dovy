# Memory safety: what Dovy guarantees, and where it stops

Most serious security bugs in C and C++ programs are memory bugs: a write past the end of a buffer, a pointer used after its memory was freed, two threads changing one value at once. Dovy is a memory-safe language: in code without `unsafe`, these bugs either do not compile or stop the computation before any memory is misused. It gets there without a garbage collector and without a borrow checker, and its [benchmarks](https://dovy.cc/benchmarks.html) are run against C.

This page says exactly what is guaranteed, which rule of the specification and which test back each guarantee, what is outside the guarantees, how C and C++ code is kept behind a boundary, and, first, how this maps to the guidance of the U.S. government on memory-safe languages. A shorter version is on [dovy.cc/safety.html](https://dovy.cc/safety.html). For passwords, encryption, TLS, input validation and signed builds, see [Security and cryptography](17-security.md).

Dovy is younger than the languages it is compared with here, and it is at 0.x. The guarantees below are the specification's, each with a test that fails when it breaks; they have not been audited by a third party, and version 0.5.0 closed holes in one of them ([below](#the-record-so-far)).

## What the U.S. government asks

Several U.S. agencies now ask software makers to move to memory-safe languages. For a team that has to answer a customer or a procurement questionnaire, this section says where Dovy stands against those documents; the rest of the page backs each answer. The documents are linked so you can read them; they recommend properties and practices and do not approve or certify any language.

- **The measurements behind it.** Microsoft: "~70% of the vulnerabilities Microsoft assigns a CVE each year continue to be memory safety issues" ([MSRC, July 2019](https://www.microsoft.com/en-us/msrc/blog/2019/07/a-proactive-approach-to-more-secure-code)). Chromium: "Around 70% of our high severity security bugs are memory unsafety problems" ([The Chromium Projects](https://www.chromium.org/Home/chromium-security/memory-safety/)). Android: memory safety issues went from 76% of its vulnerabilities in 2019 to 24% in 2024, by writing new code in memory-safe languages and leaving the existing code in place ([Google, September 2024](https://security.googleblog.com/2024/09/eliminating-memory-safety-vulnerabilities-Android.html)).
- **The White House, February 2024.** [Back to the Building Blocks](https://bidenwhitehouse.archives.gov/wp-content/uploads/2024/02/Final-ONCD-Technical-Report.pdf) names C and C++ as languages that "lack traits associated with memory safety" and says: "For new products, choosing to build in a memory safe programming language is an early architecture decision that can deliver significant security benefits." It also says that such a language "cannot eliminate every cybersecurity risk".
- **CISA and the FBI, January 2025.** [Product Security Bad Practices](https://www.cisa.gov/resources-tools/resources/product-security-bad-practices) (version 2) calls developing "new product lines for use in service of critical infrastructure" in "a memory-unsafe language (e.g., C or C++)", where a memory-safe one could be used, "dangerous", and asks makers of existing products in such languages to publish a memory safety roadmap by the end of 2025. The guidance is not binding.
- **The NSA and CISA, June 2025.** [Memory Safe Languages: Reducing Vulnerabilities in Modern Software Development](https://www.cisa.gov/resources-tools/resources/memory-safe-languages-reducing-vulnerabilities-modern-software-development) names the bugs (buffer overflow, use-after-free, data races, uninitialized memory) and the features that answer them: bounds checking, memory management by a garbage collector or by ownership, and data race prevention. Its examples of memory-safe languages are Ada, C#, Delphi/Object Pascal, Go, Java, Python, Ruby, Rust and Swift. It recommends starting "new code or projects" in a memory-safe language, since "most memory vulnerabilities arise in new code", and for existing code breaking it into "self-contained components" joined by "well-defined APIs" instead of rewriting everything.

How Dovy answers each point:

| The guidance asks for | In Dovy |
|---|---|
| Bounds checking | Every index is checked; a check is removed only where the compiler proves it ([the guarantees](#the-guarantees) below) |
| Memory managed by the language, initialized before use | Reference counting with no `free`; definite assignment; no null |
| Data race prevention by default | A data race between fibers does not compile |
| New code in a memory-safe language | Dovy's safe code is memory-safe by default, with nothing to switch on |
| Existing C and C++ kept as components behind an API | `import c` and `import cpp` bind the library as it is, and every call into it is inside `unsafe` |
| A memory safety roadmap for existing products | The `unsafe` blocks of a program and the C libraries it links are the list of what is left to move; `dovy sbom` lists the libraries in a build |

What the same guidance would have you weigh before choosing Dovy:

- Dovy is not on any agency's list of examples. Those lists are examples, not approvals, and Dovy is newer than all of them.
- The June 2025 document warns that a language with "only a niche market" or without a strong community "can bring significant challenges, even if that language has certain technical advantages". Dovy is a young language at 0.x, has one implementation and a small community. [Where it stands](https://dovy.cc/roadmap.html) is public.
- Memory safety is one measure among others. The documents ask for it together with secure development practices; [Security and cryptography](17-security.md) covers Dovy's side of those.

## One example

This C program compiles without a warning. It writes outside its array: what happens next depends on what was stored there.

```c
int seats[4] = {1, 2, 3, 4};
int seat = 7;
seats[seat] = 0;            // a write outside the array
```

The same mistake in Dovy stops at the write. The list is unchanged, nothing else in memory was touched, and the caller decides what to do with the failure:

```kotlin dovy
fun main() {
    var seats = [1, 2, 3, 4]
    let seat = seats.count + 3              // 7
    let done = catchFailure { seats[seat] = 0 }
    match done {
        Ok(_) -> print("cancelled")
        Err(f) -> print("refused: ${f.message}")
    }
    print(seats)
}
```

```text
refused: index out of range
[1, 2, 3, 4]
```

Without `catchFailure` the program ends with `failure: index out of range` and the line of the write. In a web service, the request that failed answers 500 and the server goes on serving.

## The guarantees

These hold in every build, dev and release, in code that has no `unsafe` block. "Compile time" means the program is refused; "run time" means the operation is checked as the program runs and fails instead of going on.

| Bug class | In Dovy | When | Rule | Tests |
|---|---|---|---|---|
| Out-of-bounds read or write | An index outside a list, an array, a string or a slice is a failure. The compiler removes a check only where it proves the index in range | Run time | [10.7](../spec/10-memory.md#107-safety-guarantees), [27.4](../spec/27-performance.md) | `run/memory_safety`, `run/index_out_of_range`, `run/string_slice_boundary`, `run/loop_index_proven` |
| Use after free, double free, dangling reference | Cannot be written. Every reference that is stored holds a count, an object is freed when its count reaches zero, and there is no `free` to call. A `weak` reference reads `null` once its object is gone | By construction | [10.11](../spec/10-memory.md#1011-why-safe-code-is-memory-safe-without-a-borrow-checker) | `run/memory_safety`, `run/destruction`, `run/dying_retain`, `run/cycles`, `run/element_kept` |
| A pointer into a collection that is then resized | Cannot be written: indexing gives a copy of a value or a counted reference, and a loop reads the list it started with | By construction | [10.11](../spec/10-memory.md#1011-why-safe-code-is-memory-safe-without-a-borrow-checker) | `run/memory_safety`, `errors/inout` |
| Null dereference | `T` is never null. A `T?` must be checked (`if x != null`, `?.`, `??`) before it is used | Compile time | [9.2](../spec/09-errors.md#92-null-operators-locked) | `errors/memory_safety`, `errors/nullable` |
| Uninitialized memory | A local is assigned on every path before it is read, and every field has a value before the object can be used | Compile time | [10.7](../spec/10-memory.md#107-safety-guarantees) | `errors/memory_safety`, `errors/deferred_let`, `errors/declaration_mistakes` |
| Data race | A plain object belongs to one fiber. A task may capture only what is safe to share: values, which are copied, and instances of a `shared class`, whose state is behind its lock. A `var` cannot be captured by a task | Compile time | [11.5](../spec/11-concurrency.md#115-what-may-cross-fibers), [11.6](../spec/11-concurrency.md#116-shared-class) | `errors/memory_safety`, `errors/shared`, `errors/shared_inferred`, `errors/shared_handed`, `errors/shared_channel`, `errors/locks` |
| A task that outlives what it reads | A task cannot outlive the block that started it, and cannot be stored or returned | Compile time | [11.3](../spec/11-concurrency.md#113-structured-concurrency) | `errors/tasks`, `run/structured_concurrency` |
| Integer overflow | `+`, `-`, `*` and conversions that do not fit their type are failures, in release builds too. `wrappingAdd`, `checkedAdd` and `saturatingAdd` say so when another behaviour is wanted | Run time | [2.2](../spec/02-types.md#22-primitive-types) | `run/memory_safety`, `run/overflow`, `run/narrow_overflow`, `run/explicit_overflow` |
| Wrong cast | A cast to a type the value does not have is a failure, never a reinterpretation of its bytes | Run time | [9.6](../spec/09-errors.md#96-bugs-fail-require-assert) | `run/cast_failure` |
| Stack overflow | Each function tests the room left on its stack. A recursion that does not end stops the program with `failure: stack overflow`; it never writes below the stack | Run time | [9.6](../spec/09-errors.md#96-bugs-fail-require-assert) | `src/compiler-rs/dovy_cli/tests/stack_overflow.rs` |
| Format-string bugs | There is no format string read at run time: `"$name owes ${total}"` is compiled, and a format after `:` is checked against the type of its value | Compile time | [2.3](../spec/02-types.md#23-strings) | `errors/format_specs`, `run/format_specs` |
| A resource that is forgotten | A type marked `@MustConsume` (a transaction, a reply) must reach `commit`, `rollback` or another consuming method on every path. `use` closes a resource at the end of its block | Compile time | [10.14](../spec/10-memory.md#1014-types-that-must-be-consumed), [9.7](../spec/09-errors.md#97-deterministic-cleanup) | `errors/must_consume`, `errors/must_consume_use`, `errors/use` |

The programs are in [`tests/conformance`](https://github.com/nassimus26/dovy/tree/main/tests/conformance), and both compilers, the one written in Rust and the one written in Dovy, must pass them. `errors/memory_safety.dovy` holds one mistake for each compile-time row; here are four of them with what the compiler answers:

```kotlin dovy
fun balanceOf(owner: String): Int = find(owner).balance      // find gives an Account?

fun firstRead(): Int {
    let total: Int
    return total
}

fun deposits(): Int {
    let account = Account("ada")                 // a plain class
    let first = async { account.balance += 10 }
    let second = async { account.balance += 20 }
    ...
}
```

```text
error: this may be null (its type is `Account?`)
help: check it first (`if x != null`), or use `?.` or `??`
error: `total` is read before it is assigned
error: an `async` block can use only what is safe to share between fibers, and `account` is a `Account`
help: make the class a `shared class`, or give the task a value with what it needs
```

### What a failure is

A run-time check that fails raises a *failure*: the computation stops there, cleanups run, and the failure goes up to the nearest `catchFailure`, to the task's owner, or ends the program with a trace and status 70. A web server answers 500 for that request. A failure can make a service unavailable for the caller; it cannot be used to read or write memory. A stack overflow is the one failure that always ends the whole program.

## Injection, and bugs beyond memory

These are not memory safety, but they are where much of the rest of the damage comes from.

| Bug class | In Dovy | What is not covered |
|---|---|---|
| SQL injection | Repositories and typed queries generate SQL with parameters, and `db.query(sql, params)` sends parameters apart from the text ([data guide](12-data-and-repositories.md)) | `db.query` takes a string: nothing stops a program from building that string out of input. Use parameters |
| Command injection | `os.run(program, args)` starts the program with its arguments as they are. No shell reads them, so spaces, quotes and `;` are plain characters ([17.12](../spec/17-standard-library.md#1712-running-programs)) | A program that starts `sh -c` itself |
| A route left open | With the `security` package, a route without a rule does not compile, so a new endpoint is never public by accident ([24.12](../spec/24-conveniences.md#2412-security)) | What the rule itself allows |
| Secrets in logs | A field marked `@Hidden` is left out of `print`, logs, error messages and validation errors | A secret copied into a plain `String` |
| Untrusted scripts | A script loaded into a running program gets only the capabilities its host grants: no files, network, processes or `unsafe` by default, with limits on time, memory and depth ([31.5](../spec/31-scripting.md#315-the-sandbox)) | Scripts the host does not trust at all should run in the confined worker process, as the section says |

## What is outside the guarantees

- **`unsafe`.** Inside an `unsafe` block a program may use raw pointers (`Ptr<T>`), skip a bounds check (`getUnchecked`) and call C. The block's author takes on the rules of [25.7](../spec/25-semantics.md#257-what-unsafe-code-must-not-do); breaking one is undefined behaviour, as in C. `unsafe` is a keyword, so a review finds every use with a search, and a lint reports it in application packages.
- **Foreign code.** A C or C++ function does what it does. See the next section.
- **The runtime and the compilers.** Dovy's runtime is written in Rust, with `unsafe` Rust where it manages memory and fibers, and its `crypto` package binds AWS-LC, which is C. A bug there, or a compiler bug that generates wrong code, is outside what the language can promise. This is true of every memory-safe language: the Java virtual machine and Go's runtime are C++ and assembly.
- **Deadlock and termination.** A program can still wait for ever. Lock ordering is checked for object locks ([11.6](../spec/11-concurrency.md#116-shared-class)), and a program in which every fiber waits is stopped with `failure: deadlock`, but absence of deadlock is not guaranteed.
- **Memory growth.** A program can still keep too much alive. `memory.Budget` bounds a part of a program.
- **Logic.** A memory-safe program can still check the wrong password. Memory safety removes a class of bugs, not all of them.

## C and C++ stay behind a boundary

Dovy calls C and C++ directly: `import c "sqlite3.h"` and `import cpp "shapes.hpp"` read the header and bind it, with no wrapper to write. What matters for safety is that the boundary is visible and narrow:

- **Every C or C++ function is `unsafe`.** Calling one outside an `unsafe` block does not compile (`errors/memory_safety`, `errors/c_calls`, `errors/cpp_import`). A binding package wraps the calls once in a safe API, and the rest of the program has no `unsafe` at all.
- **Pointers may be null, and say so.** A C pointer is `Ptr<T>?` unless the header says it is never null, so it is checked before use.
- **Memory is not shared by accident.** Dovy passes C a pointer that is valid for the call only. A collection passed to foreign code is a read-only view or a copy, and a Dovy collection is never backed by memory that foreign code can still write ([15.9](../spec/15-interop.md#159-safety-at-the-boundary)).
- **Failures and exceptions stop at the boundary.** What C++ throws becomes a `Result`. A Dovy failure never unwinds through C frames.
- **A sandboxed script can never reach it.** `import c`, `import cpp` and `unsafe` are refused when a script is loaded.

| Called from Dovy | What the compiler still guarantees |
|---|---|
| C, C++ | Nothing inside the call; the call site is `unsafe` |
| Rust | Memory safety, through the generated bridge. The crate's own `unsafe` code is trusted as it is in a Rust program |
| Go | Memory safety, through the generated bridge: Go values stay in Go behind handles, each on one fiber unless the project declares its type safe for concurrent use, and a Go panic is caught at the boundary |
| Python, Java | Memory safety; types are checked at run time unless stubs or signatures are known |

So a team can write new code in Dovy and keep the C or C++ it already has as a library behind `import c` or `import cpp`, moving one module at a time. The memory-unsafe part of the program is then the list of its `unsafe` blocks and the libraries they call.

## Compared with other languages

Dovy is not the only memory-safe language, and it does not claim to be safer than every other. What it offers is a combination: memory safety and data-race freedom checked by the compiler, [speed measured against C](https://dovy.cc/benchmarks.html), and code that reads like Python or Kotlin. The table says what each language's own rules prevent in ordinary code, and what the protection costs.

| | Out of bounds | Use after free | Null dereference | Data races | Integer overflow | What it costs |
|---|---|---|---|---|---|---|
| C, C++ | Not prevented | Not prevented | Not prevented | Not prevented | Signed overflow is undefined | Nothing at run time; the checking is left to the programmer and to tools |
| Rust | Checked at run time | Prevented at compile time | No null: `Option` | Prevented at compile time | Checked in debug builds; wraps in release builds unless asked | Ownership, borrowing and lifetimes to learn; no garbage collector, no counts |
| Swift | Checked at run time | Reference counting | No null: optionals | Checked at compile time in the Swift 6 language mode | Stops the program | Reference counting; cycles leak unless a link is `weak` |
| Go | Checked at run time | Garbage collector | `nil` stops the program at run time | Not prevented; a race detector finds some in testing | Wraps silently | A garbage collector |
| Java, C# | Checked at run time | Garbage collector | An exception at run time | Not prevented, though a race cannot corrupt the heap | Wraps silently unless asked (`checked` in C#) | A garbage collector and a virtual machine |
| Python | Checked at run time | Garbage collector | An exception at run time | Not prevented | Integers grow as needed | An interpreter |
| **Dovy** | Checked at run time, removed where proven | Reference counting | No null: `T?` must be checked | Prevented at compile time | A failure in every build | Reference counting, most of it removed at compile time; a cycle collector per fiber; the checks that remain |

Where another language does as well or better:

- **Rust** proves more at compile time and pays nothing at run time for it: no counts and no cycle collector. Its rules have been studied formally and its ecosystem has years of production use and tools such as Miri for `unsafe` code. Dovy accepts a small run-time cost to spare every programmer the borrow checker ([why](02-memory-model.md#why-not-a-borrow-checker)).
- **Java, C#, Go and Python** have had decades of use, audits and hardened runtimes. A garbage collector also frees cycles among shared objects, where Dovy asks for a `weak` link.
- **Swift** makes the same choices as Dovy on most rows.
- **Every language here** has an escape hatch like `unsafe`, and a runtime or a standard library that the guarantees rest on.

Against C and C++, the difference is the whole table: the mistakes of the first rows compile and run in C, and in Dovy they do not compile or stop cleanly.

## The record so far

A guarantee is worth what its history shows, so here it is.

- **0.5.0 (24 December 2026) closed holes in "a data race does not compile".** Three routes let a plain object reach a second fiber: a field of a `shared class` whose type was inferred or `lazy`, a generic function that handed its `T` to a task, and a channel of items that were not safe to share. Code that used them compiled with 0.4.0 and is refused now. The tests `errors/shared_inferred`, `errors/shared_handed` and `errors/shared_channel` keep them closed.
- **0.5.0 fixed a compiler bug that gave wrong results silently** (a block that ended by reading a number out of a local could give zero). It was a wrong value, not memory corruption, and it is the kind of bug a compiler can have: see "the runtime and the compilers" above.
- **No third party has audited the compilers or the runtime.** Reports are welcome on the [issue tracker](https://github.com/nassimus26/dovy/issues).

When another hole is found, it will be listed here with the test that closes it.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
