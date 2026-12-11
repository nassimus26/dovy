# Interoperability: Python and C

Dovy works with the code that already exists. C libraries are called directly, with no glue code, and Python modules are imported like Dovy packages, with a pinned interpreter shipped with the program. Dovy code can also be exported to both.

## Calling Python

`import py "module" as name` binds a Python module, imported on first use. Values coming from Python have the type `dyn`: members, calls, indexing, operators and keyword arguments go through to Python, and `as` converts lists, tuples, sets and dicts to Dovy collections.

```kotlin dovy preview
import py "math"
import py "json" as js

fun main() {
    print(math.gcd(48, 18))                      // 6
    let m: Map<String, dyn> = ["a": 1, "b": [1, 2, 3]]
    print(js.dumps(m))                           // {"a": 1, "b": [1, 2, 3]}
    let back = js.loads("{\"x\": [10, 20, 30], \"name\": \"dovy\"}")
    print(back["name"])                          // dovy
    let n = back["x"][2] as Int
    print(n + 1)                                 // 31
}
```

- A Python exception becomes an error that `?` returns, with Python's type, message and traceback.
- `for` walks Python iterators and generators, and `use` enters a context manager as `with` does.
- Typed bindings come from `.pyi` stubs: their functions return `Result` with the stub's types, and their classes become Dovy types.
- Lists of numbers and `Bytes` are lent to Python without a copy.
- Fibers take turns on the interpreter, and free-threaded Python builds are called in parallel.

### Python dependencies

```toml
[python]
version = "3.13"               # a pinned interpreter that dovy downloads; "system" uses the installed one

[python-dependencies]
numpy = ">=2.0"
```

Packages are installed into a private environment of the project, pinned with their hashes in `dovy.lock`, resolved per target, and shipped next to the executable by release builds, so the program runs on a machine with no Python installed.

## Writing Python modules in Dovy

A library with `[lib] type = "python"` builds a Python extension module. `@Export` makes a function, with its default and keyword arguments, or a value type, visible to Python; errors and failures are raised as exceptions, and the interpreter lock is released while the Dovy code runs.

```kotlin dovy preview
@Export
pub fun tokenize(text: String): List<String> = text.split(" ")

@Export
pub value Span(start: Int, end: Int)

@Export
pub fun widen(s: Span, by: Int): Span = Span(s.start - by, s.end + by)
```

## Moving Python code to Dovy

`dovy migrate --from python` translates Python files into Dovy, with a language model you choose as an external command, and checks each translation: the types recorded by `dovy migrate profile` while the original's tests run, the facts the analyses find, and the original tests run against the result. Functions that cannot be translated yet stay in Python behind typed stubs. The [guide for Python developers](05-dovy-for-python-developers.md) maps Python's idioms to Dovy's.

## Calling C

A `@Foreign` function is a C function, called directly. Calls are `unsafe`, so a safe wrapper is written once.

```kotlin dovy preview
@Foreign
unsafe fun strlen(s: c.Str): c.Size

// A safe wrapper, written once.
fun length(s: String): Int = unsafe { i64(strlen(s.toC())) }
```

`import c "header.h"` goes further: clang reads the header, and its functions, enum constants, simple macros and structs become a package of bindings. Here `c_import.h` is a small header of the program's own, beside system headers:

```kotlin dovy
import c "c_import.h" as local
import c "stdio.h"
import c "ctype.h"
import c "string.h"

fun main() {
    // Macros that are plain literals, with their C types.
    print(local.GREETING)
    print(local.ANSWER + 1)
    print(local.MASK)
    print(local.RATIO * 2.0)
    print(local.NEGATIVE)
    // Enum constants count on from the last value given.
    print("${local.SHADE_LIGHT} ${local.SHADE_DARK} ${local.SHADE_DARKER}")

    unsafe {
        print(local.strlen("four".toC()))
        print(local.abs(-12))
        let p = local.calloc(4, 8)
        print(p != null)
        local.free(p)

        // `FILE` is a struct that C only points to.
        let file: Ptr<stdio.FILE>? = stdio.fopen("c_import.h".toC(), "r".toC())
        if file != null {
            stdio.fgetc(file)
            print(ctype.toupper(stdio.fgetc(file)))
            stdio.fclose(file)
        }
        print(string.strcmp("a".toC(), "b".toC()) < 0)
    }
}
```

```text
hi from C
43
240
5
-3
0 10 11
4
12
true
42
true
```

C libraries come from the system, vcpkg, Conan or a Git repository (`[c-dependencies]` in `dovy.toml`), for the host and for other targets. Structs by value (`@Layout(C)`), callbacks, function pointers, variadic functions and calls from C threads are supported, and a C call from a fiber runs on its thread's stack. `@Export` also makes Dovy functions callable from C.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
