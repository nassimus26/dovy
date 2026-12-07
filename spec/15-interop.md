# 15. Interoperability

[Back to the index](../SPEC.md)

Bindings to C, C++, Python and Rust are a **Locked** requirement. The designs below are **Locked** as well.

## 15.1 Overview

| Target | Approach | Phase |
|---|---|---|
| C | Read the header and generate bindings at compile time | 1 |
| Python | Embedded CPython, in both directions | 2 |
| Rust | A generated bridge crate over the C ABI | 4 |
| Java | An embedded JVM through JNI | 3 |
| C++ | A binding generator for a practical subset | 5, in 1.0 ([Q9](decisions.md#q9)) |
| JavaScript | Through the WebAssembly targets | 4, with `wasm32-web` |

## 15.2 C

```kotlin dovy
import c "sqlite3.h" as sqlite

fun version(): String = unsafe { String.fromC(sqlite.sqlite3_libversion()) }
```

`import c` parses the header with libclang during the build and exposes its functions, structs, enums, constants and simple macros. The library to link is named in `dovy.toml`.

| C | Dovy |
|---|---|
| `int`, `long`, `size_t`, ... | `c.Int`, `c.Long`, `c.Size` (aliases of the right fixed-size type per platform) |
| `double`, `float` | `f64`, `f32` |
| `T*` | `Ptr<T>`, `Ptr<T>?` when it may be null |
| `const char*` | `c.Str`; convert with `String.fromC` and `s.toC()` |
| `struct` | A `value` with `@Layout(C)` |
| `enum` | An enum with an integer backing value |
| Function pointer | A function type marked `@Convention(C)` |
| `void*` | `Ptr<Unit>` |

- Calling a C function requires `unsafe`, because the compiler cannot check what C does with memory. A binding package wraps the calls in a safe API once.
- A top-level Dovy function that captures nothing can be passed as a C callback.
- `@Export("name")` exposes a Dovy function to C. A project of kind `c` produces a library and its header.
- Memory received from C is not reference counted. It is wrapped in a `Closeable` class whose `close()` calls the C free function.

## 15.3 Python

```kotlin dovy
import py "numpy" as np
import py "requests"

let r = requests.get("https://example.com/api", timeout = 5)?
let data: dyn = r.json()
let total = np.sum(np.array(data["values"])) as f64
```

### Calling Python

| Python | Dovy |
|---|---|
| `int` | `Int` when it fits, otherwise `BigInt` |
| `float`, `bool`, `str`, `bytes` | `f64`, `Bool`, `String`, `List<u8>` |
| `None` | `null` |
| `list`, `tuple`, `dict`, `set` | Viewed as `dyn`; converted to `List`, tuple, `Map`, `Set` with `as` |
| Object, module, function | `dyn`, or a typed binding when stubs exist |
| Exception | `Err(PyError)` with the Python type, message and traceback |
| Keyword arguments | Named arguments |
| `with` | `use` |
| Iterator, generator | `Iterable<dyn>` |
| Buffer protocol, DLPack | Zero-copy view as `List<T>`, `Array` or `Tensor` |

- Member access, calls, operators, indexing and slicing on a Python object are forwarded to Python.
- A Python call that can raise returns a `Result`, so `?` works on it.
- Python objects are reference counted by Python. Dovy holds one reference per handle and releases it when the handle goes away.
- Python packages are declared in `[python-dependencies]` and the interpreter in `[python]` ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)). `dovy build` creates and manages a private environment for them and ships it with the release build.

### Exposing Dovy to Python

A project of kind `python` builds an extension module:

```kotlin dovy
@Export
pub fun tokenize(text: String): List<String> { ... }

@Export
pub value Span(start: Int, end: Int)
```

```python
from fasttext_dovy import tokenize, Span
```

Values become Python classes, functions become Python functions, `Result` becomes a return value or a raised exception, and fibers release the interpreter lock while they run. This is the path for speeding up the hot part of a Python program without migrating the whole of it.

### The interpreter lock

Calls into Python run on a dedicated thread holding the interpreter lock, so they never stall the fiber scheduler. With a free-threaded Python build, they run in parallel on the fiber's own carrier thread.

## 15.4 Rust

Rust has no stable ABI, so Dovy does not link Rust code directly. `dovy bind rust <crate>` generates a small bridge crate that exposes the selected Rust API over the C ABI, and a Dovy package that wraps it safely. Ownership maps naturally: an owned Rust value becomes a `Closeable` Dovy class; `&T` and `&mut T` exist only for the duration of a call.

## 15.5 Java

`import java "org.apache.pdfbox.pdmodel" as pd` imports a Java package from the jars declared in `[java-dependencies]` ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)). It starts a JVM inside the process on first use and calls it through JNI; the JDK and the jars are fetched by `dovy` and shipped with the release build. It exists so that migrated code can keep using Java libraries that have no Dovy equivalent yet. It costs the JVM's memory and startup, so the migration report lists every remaining use.

## 15.6 C++

`dovy bind cpp` generates bindings for a practical subset: classes with their methods, constructors and destructors, explicitly instantiated templates, `std::string`, `std::vector`, `std::unique_ptr` and `std::shared_ptr`. Templates in general, exceptions crossing the boundary and multiple inheritance are outside the subset; the supported route for those is a thin C wrapper.

## 15.7 WebAssembly and JavaScript

The `wasm32-wasi` target runs Dovy on server-side WebAssembly runtimes. The `wasm32-web` target generates a JavaScript loader and TypeScript declarations so that exported functions can be called from a browser, and gives Dovy typed access to browser APIs and to JavaScript modules (`import js "./chart.js"`). The full design is in [chapter 23](23-targets-and-execution.md#235-webassembly).

## 15.8 Foreign calls and fibers

- A foreign call runs on the carrier thread's own stack, not on the fiber's small stack.
- A fiber is pinned to its thread for the duration of the call.
- If the call runs long, the scheduler starts a replacement carrier thread so the remaining fibers keep their parallelism.
- A callback from foreign code into Dovy runs on a temporary fiber on the same thread.

## 15.9 Safety at the boundary

| Language | What the compiler can still guarantee |
|---|---|
| C, C++ | Nothing inside the call; it requires `unsafe` |
| Rust | Memory safety, through the generated bridge |
| Python, Java | Memory safety; types are checked at run time unless stubs or signatures are known |

Objects handed to foreign code must be shareable or pinned for the duration of the call, so the data-race guarantee holds as long as the foreign code keeps its side of the contract.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
