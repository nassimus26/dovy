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

fun version(): String = unsafe {
    let v = sqlite.sqlite3_libversion() ?? return "unknown"
    String.fromC(v)
}
```

`import c` parses the header with clang during the build and exposes its functions, structs, enums, constants and simple macros. The library to link is named in `dovy.toml`.

- **What it binds.** The import binds the header's name without its extension (`sqlite3`, `stat` for `"sys/stat.h"`), or the name after `as`. Through it come the header's functions, as `@Foreign` functions; each named enum (by its tag or the typedef that names it), as a `@Layout(C)` enum backed by the enum's C integer type, whose variants are the C constants (a constant that repeats an earlier value stays only a `const`); its enum constants and its macros that are a plain number or string, as `const` with their C type; and each struct that a binding uses: a `@Layout(C)` value with its fields when every field crosses, otherwise an opaque value used through `Ptr<T>` (unions, packed or aligned structs, bit fields, arrays). Names starting with `__` are the C library's own and are left out; a struct whose tag is such a name (`typedef struct __sFILE {...} FILE`) takes its typedef's name.
- **Inline functions.** A function the header defines, `static inline` or `inline`, has no symbol to link to, as `toupper` in macOS's `<ctype.h>`. The import writes a C shim for it, `dovy_<package>_toupper`, which calls it; the shims of a header are compiled with clang once, kept with the bindings, and linked into the program, and the binding calls the shim under the function's own name. An inline function whose parameters or result need a declarator around the name (a function pointer, an array) is listed as not bound yet. Status: implemented.
- **Pointers may be null.** A pointer parameter or result is `Ptr<T>?` or `c.Str?` unless the header says it is never null (`_Nonnull`, `returns_nonnull`). Passing a non-null pointer is always fine; a result is checked, as in the example above.
- **Variadic functions.** C's `...` is a last parameter `args: c.Arg...`, in a binding and in a `@Foreign` declaration: `@Foreign unsafe fun printf(format: c.Str, args: c.Arg...): c.Int`. A call passes any number of numbers, `Bool`s, pointers, `c.Str`s and `@Layout(C)` enums after the declared parameters, each with C's promotions: integers narrower than `int`, `Bool` and their enums as `int`, `f32` as `double`, and the others as they are, so an `Int` is a `long long` (`%lld`). A `String` must be converted with `toC()`, and a struct is passed through a pointer. The call is made as the platform's C compiler makes it: `al` set on x86-64 System V, every variable argument on the stack on Apple's Arm, and `double`s in integer registers on Windows. Nothing checks the arguments against a format string.
- **What is not bound yet** is listed at the end of the generated package, with why: function pointers to variadic functions, structs by value whose layout is not plain C's, `long double`, and macros that compute their value. Using one says so: *the C header "math.h" has no `sinl`; the header declares it, but it is not bound yet: `long double` as its result*.
- **Headers are found** in the directory of the file that imports them, the project's root, the system's include paths, and those of the `[c-dependencies]`. The bindings are written to `target/<profile>/c/` and made again only when the header or a file it includes changes.
- **Libraries.** A `[c-dependencies]` entry with `system = "name"` is found with pkg-config, which gives its include paths and link flags and checks its `version`; a library pkg-config does not know is linked by its name. When the header or the library is missing, the error names the library and the command from its `install` table for this machine (12.11).

| C | Dovy |
|---|---|
| `int`, `long`, `size_t`, ... | `c.Int`, `c.Long`, `c.Size` (aliases of the right fixed-size type per platform) |
| `double`, `float` | `f64`, `f32` |
| `T*` | `Ptr<T>`, `Ptr<T>?` when it may be null |
| `const char*` | `c.Str`; convert with `String.fromC` and `s.toC()` |
| `struct` | A `value` with `@Layout(C)` |
| `enum` | An enum with an integer backing value |
| Function pointer | A function type marked `@Convention(C)` |
| `...` | A last parameter `args: c.Arg...` |
| `void*` | `Ptr<Unit>` |

- Calling a C function requires `unsafe`, because the compiler cannot check what C does with memory. A binding package wraps the calls in a safe API once.
- A `@Layout(C)` value is passed and returned by value as the platform's C compiler does: on x86-64 Linux and macOS, up to 16 bytes in general or vector registers as its fields say, larger ones on the stack; on Arm, up to four floats of one type in vector registers, other structs up to 16 bytes in general registers, larger ones by a pointer to a copy; on x86-64 Windows, structs of 1, 2, 4 or 8 bytes as an integer and others by a pointer to a copy. Larger results come back through a hidden pointer. This holds both ways: calling C, and C calling `@Export` functions and callbacks.
- A top-level Dovy function that captures nothing can be passed as a C callback: where a `@Convention(C) (A) -> R` is expected, its name gives its address, if its parameter and result types are exactly `A` and `R`. A `@Foreign` function gives the C function's own address. `import c` binds a C function pointer, or a typedef of one, as such a type, nullable unless the header says otherwise. A value of such a type is called like a function, inside `unsafe`, on the carrier's stack like any C call; a nullable one is checked first.
- `@Export("name")` exposes a Dovy function to C under that symbol, or under its package path and name joined by `_` (25.8). Its parameters and result cross the C boundary like a `@Foreign` function's. A project with `[lib] type = "c"` in its manifest is a C library (12.5): it is built from `src/lib.dovy`, needs no `fun main`, and `dovy build` writes `lib<name>.a`, a shared library (`lib<name>.so`, `lib<name>.dylib`) that exports only the `@Export` functions, and `include/<name>.h`, which declares them with the `<stdint.h>` types:

```c
int64_t mathlib_add(int64_t a, int64_t b);
int32_t ml_length(const char *text);
```

The runtime is inside both libraries and starts at the first call from C: its workers are threads of their own, so no thread of the host becomes a carrier. A program that links the static archive also links the system's thread library.

```kotlin dovy
import c "stdlib.h"

fun descending(a: Ptr<Unit>?, b: Ptr<Unit>?): c.Int {
    if a == null or b == null {
        return 0
    }
    let x = unsafe { a.cast<i64>().read() }
    let y = unsafe { b.cast<i64>().read() }
    return if x > y { -1 } else if x < y { 1 } else { 0 }
}

fun sortDescending(p: Ptr<i64>, count: Int) = unsafe {
    stdlib.qsort(p.cast<Unit>(), u64(count), 8, descending)
}
```
- Memory received from C is not reference counted. It is wrapped in a `Closeable` class whose `close()` calls the C free function.

What `import c` generates is ordinary Dovy, which a binding package may also write by hand for a function a header hides behind a macro:

```kotlin dovy
@Foreign("strlen")
unsafe fun strlen(s: c.Str): c.Size
```

- `@Foreign` declares a C function without a body. The symbol is the function's name unless the annotation gives one. A C function is `unsafe` to call. Its parameters and result are what crosses the C boundary by value ([25.8](25-semantics.md#258-layout-at-the-c-boundary)): numbers, `Bool`, `Char`, `Ptr<T>`, `c.Str`, and `Ptr<T>?` and `c.Str?`, which are null pointers when null. Anything else is a compile error at the declaration.
- **`c.Str`.** `s.toC()` copies the text with a zero byte at its end. The copy lives until the end of the `unsafe` block that made it, however the block ends, so a C function may read it during any call in that block and must not keep it. `String.fromC(p)` copies a C string, from a `c.Str` or a `Ptr<c.Char>` or `Ptr<u8>`, into a new `String`; the C memory stays C's.
- **`Ptr<T>`** has `read()`, `write(value)`, `offset(count)` (in elements of `T`), `cast<U>()` and `address`. Reading and writing need `unsafe`, and `T` must have a C layout. A `Ptr` is never constructed in Dovy: C gives it, and `null` is its nullable form. `c.Str` gives its bytes as `bytes()`.
- The `c.` types are `Char`, `SChar`, `UChar`, `Short`, `UShort`, `Int`, `UInt`, `Long`, `ULong`, `LongLong`, `ULongLong`, `Size`, `SSize`, `IntPtr`, `UIntPtr`, `PtrDiff`, `Float`, `Double`, `Bool` and `Str`. `c.Long` is 32 bits on Windows and 64 elsewhere.
- Status: `@Foreign`, `c.` types, `c.Str`, `Ptr<T>`, the carrier's stack (15.8), `import c`, system libraries in `[c-dependencies]`, C callbacks, calls through C function pointers and `@Export` are implemented. C calling Dovy on a thread Dovy did not start and C libraries (`[lib] type = "c"`: an archive and a shared library on macOS and Linux, a `.lib`, a DLL and its import library on Windows, and the same for other targets, built with LLVM's tools) are implemented, and so are structs by value with `@Layout(C)`, checked against the C compiler on x86-64 and Arm, and C enums as `@Layout(C)` enums, both from `import c` and in a C library's header. Variadic C functions such as `printf` are implemented, checked against the C library on x86-64 and Arm Linux and against the convention's disassembly for Apple's Arm and Windows. Libraries that `dovy` builds itself from Git, source archives, vcpkg and Conan are implemented (12.11), for the host and for other targets, and on Windows with MSVC.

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

- The project has `[lib] type = "python"` and is built from `src/lib.dovy`, like a C library. `dovy build` writes `<name><suffix>`, with the suffix of the Python that builds it (`fasttext.cpython-313-x86_64-linux-gnu.so`), which exports only `PyInit_<name>`. Python itself is not linked into it: the interpreter that imports the module provides it.
- In such a project, `@Export` exports to Python, under the function's or value's name or the one the annotation gives (`@Export("first")`). Each exported function needs written parameter and result types.
- Arguments are converted as `as` converts a `dyn` from Python, by the parameter's written type: `f64` also takes an `int`, a `T?` takes `None`, an exported value takes an instance of its class, and `List<V>` a list of them. Keyword arguments name the parameters. A parameter with a default value is optional: when Python leaves it out, the Dovy default applies, computed by the Dovy function itself (the glue calls it with the given arguments, those after a left-out one by name), so `greet("Ada", times=2)` works and `end=None` passes `null` rather than the default. At most 6 parameters of one function have defaults. A wrong type, a missing or an extra argument raises `TypeError`.
- Results go back as 15.3's table converts Dovy values, exported values as instances of their class. A `Result`'s `Err` raises: a `PyError` with the type it had, another error a `RuntimeError` with its message. A failure of the Dovy function raises a `RuntimeError` with the failure's message instead of ending the process.
- An exported value is a Python class with the value's fields as attributes, in `__slots__` and `__match_args__`, constructed with them in order; its instances are immutable, equal when their fields are, and hashed by them.
- The module's C code gives the interpreter lock back (`Py_BEGIN_ALLOW_THREADS`) and the call runs on a fiber of Dovy's runtime, which takes the lock again only while it converts. Python threads calling into the module run in parallel while their Dovy code runs. Python's exceptions are kept per thread, so the fiber returns an exception object and the C code raises it on the calling thread.

### The interpreter lock

Calls into Python run on a dedicated thread holding the interpreter lock, so they never stall the fiber scheduler. With a free-threaded Python build, they run in parallel on the fiber's own carrier thread.

### Status

- Implemented:
  - `import py "module"` and `import py "module" as name`. The name is the module as `dyn`, imported when it is first used, and a missing module fails the program with Python's error.
  - The project's own Python modules live in `python/` beside `src/`: the program finds them first, from the project when it is built for development and from `lib/python` beside the executable, where a release build ships them with the packages of `[python-dependencies]`.
  - Member access, calls, indexing and operators on Python objects, forwarded through `dyn` (2.15). Code that imports Python gets no `dyn` warning, because its values are dynamic by design.
    - Operators `+ - * / %` and comparisons are applied by Python when either side is a Python object.
    - Named arguments are passed as keyword arguments.
    - A call that raises gives a failed `dyn`. `?` returns its error, a `PyError`. Any other use of it fails the program with the message and Python's stack, including a call left unused as a statement.
    - `as` converts Python lists, tuples, sets and dicts to `List`, `Set` and `Map`, element by element.
    - `for` goes over a Python iterator or generator.
    - `use` enters a context manager and exits it at the end of the block, as Python's `with` does.
  - Conversions:
    - `int` (a `BigInt` past `Int`), `float`, `bool`, `str` and `None` become Dovy values;
    - `bytes` becomes `Bytes`;
    - every other object stays a Python object behind `dyn`;
    - Dovy's `Int`, `BigInt`, `f64`, `Bool`, `String`, `Bytes`, `null`, lists, and maps with `String` keys go the other way.
  - The `python` package for typed code:
    - `module`, `eval`, `exec`;
    - `PyObject`, whose methods (`attr`, `call`, `callWith` with keyword arguments, `invoke`, `get`, `set`, `len`, `toInt`, `toFloat`, `toList`, `toDyn`) return `Result<_, PyError>`;
    - `PyError`, which holds the exception's type name, its message and the formatted traceback.
  - Typed bindings from stubs. When a module `import py` names has a `.pyi` stub (in the project's `stubs` directory, a directory of `DOVY_PYTHON_STUBS`, or the environment of `[python-dependencies]`, where `types-*` packages and packages with their own stubs install them), its name is a typed binding instead of `dyn`:
    - a function whose parameters and result have Dovy types (`int`, `float`, `bool`, `str`, `bytes`, `None`, `X | None`, `list[X]`, `dict[str, X]`) is a method returning `Result<T, PyError>`, checked when the program is compiled; a parameter with a default is optional, passed by position while none before it is left out and by name after, and keyword-only parameters are passed by name;
    - a variable is a property of its type;
    - `tuple[A, B, ...]` whose elements have those scalar types is a Dovy tuple `(A, B, ...)` both ways, with its length and element types checked when Python returns it; `tuple[X, ...]` is `List<X>`;
    - a class of the stub is a typed wrapper: the module gets a constructor method named like the class, whose parameters come from `__init__` and which returns `Result<Wrapper, PyError>`; the wrapper's attributes and properties are typed properties, its methods are methods returning `Result<T, PyError>`, the stub's classes in parameters and results pass the wrapped object, and `pyObject` gives the instance as `dyn`. `module.Class` names the wrapper as a type (`fun far(p: geo.Point): ...`), and static and class methods are its static methods, called on the class object (`geo.Point.parse(text)`). Class variables and nested classes are left to `pyObject`;
    - overloaded and `async` functions and functions with `*args` take `dyn` arguments and give `dyn`; every other type is `dyn`;
    - `pyModule` gives the module itself as `dyn`, for what the stub leaves out.
  - Buffers:
    - `python.view(list)` lends a list of integers (`u8` to `Int`) or floats (`f32`, `f64`) to Python as a read-only `memoryview` without copying it, and `python.viewBytes(bytes)` lends `Bytes`. The buffer stays counted while a view of it lives (the view holds a capsule that gives the count back), so a later change in Dovy copies first and the view never changes.
    - `Bytes` cross to Python with one copy from Dovy's buffer, and `bytes` and `bytearray` come back with one copy through the buffer protocol.
    - `PyObject.toBytes()`, `toInts()` and `toFloats()` read any object with the buffer protocol (`memoryview`, `array.array`, NumPy arrays) with one copy, by its format.
  - `[python]` and `[python-dependencies]` (12.11): see the status there.
  - Extension modules from `@Export`, `[lib] type = "python"`, on macOS, Linux and Windows (with the MSVC tools: `cl.exe` compiles the module's C code and `link.exe` links the `.pyd` against the interpreter's import library; tested on Windows in CI), as *Exposing Dovy to Python* describes. For another target (`dovy build --target linux-arm64`, 23.4) the module is compiled against the headers of the interpreter `[python] version` pins for that target, which `dovy` downloads, named with that target's `EXT_SUFFIX`, and linked with LLVM's tools and the target's sysroot; macOS and Linux targets, x64 and Arm.
  - The bridge is written in Dovy over CPython's C API (`@Foreign`, 15.2). It needs Python 3.12 or newer. It is linked only into programs that use it: with the interpreter `[python] version` pins (12.11), or with the flags `python3-config --ldflags --embed` gives for the installed one, where `DOVY_PYTHON_CONFIG` or `DOVY_PYTHON` choose another Python. Windows installers have no `python3-config`, so there `dovy` links `libs\python3XY.lib` under the interpreter's `sys.base_prefix`, and the program finds the DLL where the installer put it, on the PATH.
- The interpreter lock:
  - One fiber at a time enters Python, through a `shared` lock object, so other fibers park instead of blocking their carrier.
  - The fiber inside moves to the runtime's dedicated thread, a carrier outside the pool that never steals, is never stolen from and is never preempted, and takes the interpreter lock there with `PyGILState_Ensure`. It moves back to its carrier when it leaves, so a long Python call holds that thread and the pool keeps running the other fibers. A fiber that cannot move (a thread's own, such as `main`'s, or one inside a call from C) works where it is, pinned.
  - On a free-threaded build (3.13t and later), found when Python starts with `sys._is_gil_enabled()`, fibers skip the lock and call Python in parallel, each pinned to its own carrier while it holds a thread state. `python.freeThreaded()` says which.
- Not yet:
  - writable views for `inout`, buffers from Python taken over without a copy, and DLPack;
  - generic classes and protocols from stubs;
  - extension modules for another target on Windows or musl (a Windows module is linked by the MSVC tools on Windows; musl builds of CPython are static and load no modules).

## 15.4 Rust

Rust has no stable ABI, so Dovy does not link Rust code directly. `dovy bind rust <crate>` generates a small bridge crate that exposes the selected Rust API over the C ABI, and a Dovy package that wraps it safely. Ownership maps naturally: an owned Rust value becomes a `Closeable` Dovy class; `&T` and `&mut T` exist only for the duration of a call.

## 15.5 Java

`import java "org.apache.pdfbox.pdmodel" as pd` imports a Java package from the jars declared in `[java-dependencies]` ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)). It starts a JVM inside the process on first use and calls it through JNI; the JDK and the jars are fetched by `dovy` and shipped with the release build. It exists so that migrated code can keep using Java libraries that have no Dovy equivalent yet. It costs the JVM's memory and startup, so the migration report lists every remaining use.

## 15.6 C++

`dovy bind cpp` generates bindings for a practical subset: classes with their methods, constructors and destructors, explicitly instantiated templates, `std::string`, `std::vector`, `std::unique_ptr` and `std::shared_ptr`. Templates in general, exceptions crossing the boundary and multiple inheritance are outside the subset; the supported route for those is a thin C wrapper.

## 15.7 WebAssembly and JavaScript

The `wasm32-wasi` target runs Dovy on server-side WebAssembly runtimes. The `wasm32-web` target generates a JavaScript loader and TypeScript declarations so that exported functions can be called from a browser, and gives Dovy typed access to browser APIs and to JavaScript modules (`import js "./chart.js"`). The full design is in [chapter 23](23-targets-and-execution.md#235-webassembly).

## 15.8 Foreign calls and fibers

- A foreign call runs on the carrier thread's own stack, not on the fiber's, whose pages would then stay with a fiber that only waits. On Linux and macOS it is the stack the system gave the thread: a carrier's own code parks for good once the thread has started, and `main` runs on a stack of the runtime's ([9.6](09-errors.md)), so what is left of the thread's stack under those frames is free, and the C calls of every fiber the carrier runs go there. A C library that measures the depth of its calls against its thread's stack, as CPython 3.14 does, finds itself inside it, whichever fiber calls. The call site passes the arguments in slots, and a thunk of the C calling convention makes the call there. A C call made while another runs on that stack, as from a callback, runs where it is. On a thread Dovy did not start, a stack of 8 MiB is made for C at the first call. Status: on Windows, whose thread block records the stack's bounds, a C call still runs on the fiber's stack.
- A fiber is pinned to its thread for the duration of the call.
- If the call runs long, the scheduler starts a replacement carrier thread so the remaining fibers keep their parallelism.
- A callback from foreign code into Dovy runs on the same thread, as the fiber that made the C call, on the stack the C code runs on. That fiber stays on its carrier until the callback returns, so it may park: other fibers keep the carrier busy meanwhile, and their own C calls run on their stacks. A call from a thread Dovy did not start, such as a thread of the host program calling a C library, runs on a temporary fiber of Dovy's pool while that thread waits; the fiber may park like any other, and is freed when the call returns. A failure in a call from C ends the program, since it cannot unwind into C (15.9).
- A failure cannot unwind through C frames: when a Dovy function C called fails, the program ends with the failure and its trace.

## 15.9 Safety at the boundary

| Language | What the compiler can still guarantee |
|---|---|
| C, C++ | Nothing inside the call; it requires `unsafe` |
| Rust | Memory safety, through the generated bridge |
| Python, Java | Memory safety; types are checked at run time unless stubs or signatures are known |

Objects handed to foreign code must be shareable or pinned for the duration of the call, so the data-race guarantee holds as long as the foreign code keeps its side of the contract.

### Views of the same memory

A `List<T>` of values and a `Tensor` are copy-on-write buffers with a count ([10.4](10-memory.md)). An `Array<T, N>` is not: it is stored inline, in its variable ([2.8](02-types.md#28-arrays)), so to be shared with foreign code it is first copied into a counted buffer (its *promotion*), which costs one copy of `N` elements, made at the call and counted by the profiler; the rules below then apply to that buffer, and an `inout` array is copied back into the variable when the call returns. Sharing a buffer with foreign code without a copy follows four rules, and a case that satisfies none of them copies:

| Case | Rule |
|---|---|
| Dovy passes a collection | The foreign side gets a **read-only view** and holds one count on the buffer for as long as it keeps the view, during the call or after it. It is one more holder of a snapshot: a later mutation in Dovy finds the buffer shared and copies first, so the view never changes and never dangles |
| Dovy passes a collection as `inout` | The buffer is made unique, and the foreign side gets a **writable view for the duration of the call**. When the call returns, the binding asks the protocol whether the foreign side released the view (the buffer protocol's release call, DLPack's deleter). If it did, Dovy keeps the buffer. If it did not, the buffer is **given to the foreign side** and Dovy continues with a copy made at the return: the foreign side may go on writing its buffer, but no longer the one Dovy reads, and Dovy never reads memory a foreign writer may be changing. A retained writable view is reported by a lint when seen in tests and counted by the profiler. A protocol that cannot say whether the view was released (C, a raw pointer) is passed a copy unless the call is in an `unsafe` block, whose author then answers for it ([15.2](#152-c)) |
| Foreign code returns a buffer | It stays a foreign handle (`np.NDArray<T>`, `dyn`) that forwards every access. Converting it with `as` to `List<T>`, `Array` or `Tensor` is without a copy only when the buffer is read-only, or when Dovy holds the only reference to its owner and so takes it over; otherwise the conversion copies. A Dovy collection is therefore never backed by memory that foreign code can still write |
| A device operation outlives the call | A GPU operation holds a count on every buffer it reads or writes until it completes. Reading its result waits for it, and a failure on the device is the `Err` of that read ([27.7](27-performance.md#277-gpu-programming)) |

- Read-only is enforced where the protocol can express it: the buffer protocol's read-only flag, the read-only flag of DLPack 1.0. A consumer that only speaks an older DLPack gets a copy unless the call is `inout`.
- Another fiber that holds the same collection holds its own count, so none of the above changes what it sees.
- **Read-only means no foreign writer at all.** A view passed read-only is created from a buffer Dovy owns alone or shares only with other Dovy holders; a buffer that came from foreign code and may still have a foreign writer is copied before it is passed read-only to anyone, so two foreign holders of one storage can never disagree on whether it is writable.
- A device that fails while Dovy waits to read a result fails that read with an `Err`; the buffers it held are released when the device reports the failure, not before, so a host copy never reads memory a device is still writing.
- C has no such protocol. A pointer passed to C is valid for the call only, and keeping it longer is the `unsafe` block's responsibility ([15.2](#152-c)).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
