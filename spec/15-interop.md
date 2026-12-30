# 15. Interoperability

[Back to the index](../SPEC.md)

Bindings to C, C++, Python, Rust and Go are a **Locked** requirement. The designs below are **Locked** as well.

## 15.1 Overview

Using a library of another language takes one command and one import, the same way for every language: `dovy add` writes the dependency into `dovy.toml`, resolves it from the place its own community publishes it, pins it in `dovy.lock`, builds or installs it, and makes its typed bindings; `import` then gives the library to the program with types the compiler checks and the editor completes. Nobody writes glue code, a C layer, a build script or a stub file by hand, and nobody installs a package manager or a toolchain ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)).

| Target | Adding a library | Using it | Approach | Phase |
|---|---|---|---|---|
| C | `dovy add --c sqlite3` | `import c "sqlite3.h"` | Read the header and generate bindings at compile time | 1 |
| Python | `dovy add --python pandas` | `import py "pandas"` | Embedded CPython, in both directions; typed from first-party bindings, the package's own types, typeshed or generated stubs | 2; one-step flow in 9 |
| Rust | `dovy add --rust serde_json` | `import rust "serde_json"` | Cargo builds the crate; its public API is read from rustdoc and a bridge is generated for exactly the items used | 9 |
| Go | `dovy add --go github.com/google/uuid` | `import go "github.com/google/uuid"` | Go builds one cgo archive of the packages used; their API is read from the compiler's export data and typed bindings are generated | 9 |
| Java | `dovy add --java org.apache.pdfbox:pdfbox:3.0.3` | `import java "org.apache.pdfbox.pdmodel"` | Compiled into the release by GraalVM Native Image, or a JVM inside the program | 7 |
| C++ | `dovy add --c fmt` | `import cpp "fmt/core.h"` | A binding generator for a practical subset | 11, in 1.0 ([Q9](decisions.md#q9)) |
| JavaScript | `dovy add --js chart.js` | `import js "chart.js"` | Through the WebAssembly targets | 9, with `wasm32-web` |

**Native first.** Where Dovy has its own rewrite of a library, written in Dovy (the deep-learning stack instead of PyTorch, `learn` instead of scikit-learn, the database drivers instead of psycopg, `http` instead of `requests`), adding or importing the Python package gives the native one, and the foreign one is installed only for what the native one does not cover ([15.10](#1510-native-dovy-libraries-first)).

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
- **Libraries.** A `[c-dependencies]` entry with `system = "name"` is found with pkg-config, which gives its include paths and link flags and checks its `version`; a library pkg-config does not know is linked by its name. `dovy add --c <name>` writes the entry (12.4): it finds or builds the library, looks for its header with clang (`<name>.h`, without the `lib` prefix, and in a directory of that name) and prints the `import c` line; when the library is not there, `dovy.toml` and `dovy.lock` stay as they were. When the header or the library is missing, the error names the library and the command from its `install` table for this machine (12.11).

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
- A top-level Dovy function that captures nothing can be passed as a C callback: where a `@Convention(C) (A) -> R` is expected, its name gives its address, if its parameter and result types are exactly `A` and `R`. A `@Foreign` function gives the C function's own address. `import c` binds a C function pointer, or a typedef of one, as such a type, nullable unless the header says otherwise. A value of such a type is called like a function, inside `unsafe`, on the carrier's stack like any C call; a nullable one is checked first. It is the address of code, so it is safe to share between fibers (11.5): a value holding only such pointers and plain data can be used from `async` blocks. A class field of such a type is called the same way, `field(args)`.
- `@Export("name")` exposes a Dovy function to C under that symbol, or under its package path and name joined by `_` (25.8). Its parameters and result cross the C boundary like a `@Foreign` function's. Its `requires` is checked when C calls it (32.6). A project with `[lib] type = "c"` in its manifest is a C library (12.5): it is built from `src/lib.dovy`, needs no `fun main`, and `dovy build` writes `lib<name>.a`, a shared library (`lib<name>.so`, `lib<name>.dylib`) that exports only the `@Export` functions, and `include/<name>.h`, which declares them with the `<stdint.h>` types:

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

- `@Foreign` declares a C function without a body. The symbol is the function's name unless the annotation gives one. Two declarations may give one C function other types: each call is by its own. A C function is `unsafe` to call. Its parameters and result are what crosses the C boundary by value ([25.8](25-semantics.md#258-layout-at-the-c-boundary)): numbers, `Bool`, `Char`, `Ptr<T>`, `c.Str`, and `Ptr<T>?` and `c.Str?`, which are null pointers when null. Anything else is a compile error at the declaration. `@Foreign(writes = false)` says that the C function writes no memory of the program's and calls nothing back, so that a recorded run can hold its result ([33.4](33-costs-states-compatibility.md#334-recorded-runs)).
- **`c.Str`.** `s.toC()` copies the text with a zero byte at its end. The copy lives until the end of the `unsafe` block that made it, however the block ends, so a C function may read it during any call in that block and must not keep it. `String.fromC(p)` copies a C string, from a `c.Str` or a `Ptr<c.Char>` or `Ptr<u8>`, into a new `String`; the C memory stays C's.
- **`Ptr<T>`** has `read()`, `write(value)`, `offset(count)` (in elements of `T`), `cast<U>()` and `address`. Reading and writing need `unsafe`, and `T` must have a C layout. Generic code names that with the prelude's marker trait `CLayout`, which every type of C layout has and no other: `fun first<T: CLayout>(p: Ptr<T>): T = unsafe { p.read() }`. A `Ptr` is never constructed in Dovy: C gives it, and `null` is its nullable form. `c.Str` gives its bytes as `bytes()`.
- The `c.` types are `Char`, `SChar`, `UChar`, `Short`, `UShort`, `Int`, `UInt`, `Long`, `ULong`, `LongLong`, `ULongLong`, `Size`, `SSize`, `IntPtr`, `UIntPtr`, `PtrDiff`, `Float`, `Double`, `Bool` and `Str`. Each is an alias of the Dovy type of the target's C type: `c.Long` and `c.ULong` have 32 bits on Windows and where an address has 32 (WebAssembly and microcontrollers), and 64 elsewhere; `c.Size`, `c.SSize`, `c.IntPtr`, `c.UIntPtr` and `c.PtrDiff` are as wide as an address. A number converts to one of them by its name, `c.Size(n)`, as with `u64(n)` ([2.2](02-types.md#22-primitive-types)), so that one program builds for every target.
- Status: `@Foreign`, `c.` types, `c.Str`, `Ptr<T>`, the carrier's stack (15.8), `import c`, system libraries in `[c-dependencies]`, C callbacks, calls through C function pointers and `@Export` are implemented. C calling Dovy on a thread Dovy did not start and C libraries (`[lib] type = "c"`: an archive and a shared library on macOS and Linux, a `.lib`, a DLL and its import library on Windows, and the same for other targets, built with LLVM's tools) are implemented, and so are structs by value with `@Layout(C)`, checked against the C compiler on x86-64 and Arm, and C enums as `@Layout(C)` enums, both from `import c` and in a C library's header. Variadic C functions such as `printf` are implemented, checked against the C library on x86-64 and Arm Linux and against the convention's disassembly for Apple's Arm and Windows. Libraries that `dovy` builds itself from Git, source archives, vcpkg and Conan are implemented (12.11), for the host and for other targets, and on Windows with MSVC.

## 15.3 Python

```kotlin dovy
import py "numpy" as np
import py "statistics"

let values = np.array([1.0, 2.0, 4.0])
let middle = statistics.median([1, 2, 4]) as Int
let total = np.sum(values) as f64
```

### Adding a package in one step

```
$ dovy add --python pandas --typed
  python   3.13.9 (pinned; none was set)
  resolve  pandas 2.2.3, numpy 2.1.3, python-dateutil 2.9.0, pytz 2024.2, tzdata 2024.2, six 1.16.0
  install  target/python/3.13 (6 wheels, from the shared cache)
  types    python.pandas, Dovy's typed binding
  use      import py "pandas" as pd
```

- `dovy add --python <name>` (also `dovy add py:<name>`), with a requirement (`pandas@2.2`, `"pandas>=2.2,<3"`), extras (`--extras sql,excel`), an `--index`, a repository (`--git URL` with `--tag`, `--branch` or `--rev`) or `--typed`, does everything at once: writes the `[python-dependencies]` entry, pins an interpreter in `[python]` when there is none (the newest Python the bridge supports), resolves the whole graph for every target the project builds for, writes `dovy.lock`, installs the project's environment and makes the package's typed bindings. `dovy remove --python <name>` undoes it, dropping the packages nothing else needs. Writing the entry into `dovy.toml` by hand and running `dovy build` does the same.
- **The installer is uv**, which `dovy` fetches as a pinned tool into its cache like vcpkg ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)): it resolves for each target's platform tags and markers, installs from a content-addressed cache shared by every project on the machine (a wheel is downloaded once and linked into each environment), and installs from the lock with its hashes. `[python] installer = "pip"` uses the interpreter's own pip instead, with the same lock.
- **Packages from Git.** `tidy = { git = "github.com/acme/tidy", tag = "v1.4" }` (or `branch`, `rev`, or none of them for the newest version tag) builds the package's wheel from that commit, once for each project. A build runs the package's own code, so the project must allow it with `[python] allow-source = true`; `dovy add` never writes that line itself. The lock file pins the commit, not the wheel's hash, since the same source does not give the same bytes on every machine. A wheel with compiled code is for this machine's target only, and another target stops the build with a message.
- **Isolated environments.** Each project has its own environment per interpreter and target, under `target/python/`, never the system's Python, the user's site-packages or an activated virtual environment, and `PYTHONPATH` and `PYTHONHOME` from the shell are ignored when the program starts. Two projects on one machine can pin different versions of the same package. `dovy python` runs the project's interpreter in its environment, for a REPL or a script, and `dovy python -m pip list` shows what is installed.

### Typed imports

`import py` gives typed bindings whenever any source of types exists, and the compiler takes the first that does:

1. **A native Dovy library** that replaces the package ([15.10](#1510-native-dovy-libraries-first)).
2. **A first-party typed binding**, a package under `python.` (`python.numpy`, `python.pandas`, ...), which `import py "pandas"` selects when the dependency says `typed = true`, as `dovy add --python pandas --typed` writes it: the program writes the Python name and gets the binding's types. A name the binding lacks comes from the Python module as it would without it, and `x.py` gives a bound value to such a name. The project asks for it because the binding's calls are Dovy's and not always Python's: `pd.readCsv` gives a `Result`, and `np.array` takes a flat list and a shape. A module inside the package (`numpy.linalg`) is not bound.
3. **The package's own types**: its `.pyi` stubs, or the annotations of its `.py` sources when it ships `py.typed`, read without running it.
4. **Typeshed**: the `types-<name>` package, which `dovy add` adds and locks by itself when it exists.
5. **Generated stubs**: `dovy` reads the source of a package that says nothing of its types, without importing it, and writes stubs from what it finds: annotations, `bool` and `str` defaults, and the types in docstrings in the NumPy, Google and Sphinx styles. Numbers and results a docstring gives are left out, since `int` there often means any number, and so are the classes, whose members the source may not all show, and the functions that give no type at all, which stay `dyn`. A function that a module takes by name from a compiled one (`from ._native import area`) gets its parameters from the signature that CPython's own functions, PyO3 and Cython (`embedsignature`) leave in the compiled file as text: the file is read, never loaded, and the function stays `dyn` when it says no type or when two signatures bear its name. They are kept in `target/python/stubs/` and made again when the locked packages change. `generate-stubs = false` on the dependency turns this off.

Whatever none of them types stays `dyn`, as 15.3 describes. `dovy check --python-types` lists each name of a Python module the program uses through `dyn`, with its first place and where the type would come from, and a stub written in the project's `stubs/` directory always wins:

```
$ dovy check --python-types
plain, typed from target/python/stubs/plain/__init__.pyi
    any_of  src/main.dovy:18:11
    to type them: copy that stub to stubs/plain/__init__.pyi and say more there
statistics has no types: it is Python's own, or outside the project's environment
    median  src/main.dovy:25:11 and 1 more
    to type them: write stubs/statistics/__init__.pyi
```

A function whose signature is only partly typed is shown with it, `scale(x: dyn, by: Int? = null): f64`. The list holds the names taken from modules, not the members of the objects they give.

### Calling Python

| Python | Dovy |
|---|---|
| `int` | `Int` when it fits, otherwise `BigInt` |
| `float`, `bool`, `str`, `bytes` | `f64`, `Bool`, `String`, `Bytes` |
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
  - *Adding a package in one step*, in both compilers: `dovy add --python` with a requirement, `--extras`, `--index`, `--git` and `--typed`, `dovy remove --python`, `dovy python`, the interpreter pinned when none is, and uv (0.14.0, fetched into `dovy`'s cache and checked against its hash) as the installer; `installer = "pip"` keeps pip. The types come from the package's own stubs, from typeshed, whose `types-<name>` package `dovy add` takes when it holds nothing but stubs and is written for the installed major version, and from the package's source, read by one program that both compilers run (`pystubs_gen.py`): whole for a package with `py.typed`, else as *Typed imports* says. A module whose names are not all in sight (compiled, `import *` from another package, a `__getattr__`) stays `dyn`. A stub that takes names from the files beside it (`from ._parser import parse as parse`) is followed to them. Calling a member that is `dyn` calls the value it holds. `dovy check --python-types` lists the names of modules that stay `dyn`.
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

A Rust crate is used like a Dovy package: added by name, imported, and called with its own types, safely, with no C layer written by anyone.

```
$ dovy add --rust serde_json
  rust     1.100.0 (pinned toolchain; none was set)
  resolve  serde_json 1.0.133, serde 1.0.215, itoa 1.0.14, memchr 2.7.4, ryu 1.0.18
  use      import rust "serde_json" as json
```

```kotlin dovy
import rust "serde_json" as json
import rust "tokenizers"

@Derive(Json)
value Order(id: Int, items: List<String>, total: f64)

fun roundTrip(o: Order): Result<Order, RustError<json.Error>> {
    let text = json.to_string(o)?
    return json.from_str<Order>(text)
}

fun count(text: String): Result<Int, RustError<tokenizers.Error>> {
    let tok = tokenizers.Tokenizer.from_pretrained("bert-base-uncased", null)?
    let enc = tok.encode(text, true)?
    return Ok(enc.get_ids().count)
}
```

### Adding a crate

- `dovy add --rust <crate>` (also `dovy add rust:<crate>`), with a requirement (`serde_json@1.0`), `--features a,b`, `--no-default-features`, or `--git`, `--tag`, `--branch`, `--rev` and `--path` for a crate outside crates.io, writes the `[rust-dependencies]` entry, pins a Rust toolchain in `[rust]` when there is none, resolves the crate graph with Cargo's own resolver, writes it into `dovy.lock`, and builds the bindings. `dovy remove --rust <crate>` undoes it.
- **The toolchain is `dovy`'s.** `[rust] version` pins a Rust release, which `dovy` downloads into its cache with the standard library of every target the project builds for, and records in the lock file; nothing is installed with rustup and nothing outside the cache changes. The installed release is used when it is the pinned one. With no `[rust] version`, the installed Rust is used, or a release `dovy` fetches when there is none. `"system"` uses the installed `cargo` and `rustc` when their version is new enough.
- **Cargo builds it.** `dovy` writes one bridge crate for the whole program in `target/rust/bridge`, which depends on every crate of `[rust-dependencies]` (of the project and of its Dovy dependencies), and runs Cargo on it with `--locked --offline` after fetching: one build, one copy of `std`, one copy of each shared crate, linked into the program as a static library, so the result is still one executable (F4). For WebAssembly, Rust's own `std` is built too: the first build fetches the crates that it needs, and later ones need no network. Build scripts and procedural macros run in the build sandbox of 12.11, with no network.

### Generated bindings

`import rust "crate"` binds the crate's root module, and `import rust "crate::path::module"` a module inside it. The compiler reads the crate's public API from rustdoc's JSON output for the locked version (the format is fixed by the pinned toolchain) and gives the program a Dovy package with the crate's types, functions, methods, traits and constants, which the checker, the editor and `dovy doc` see like any other package.

- **The program holds only what it uses.** `dovy` writes a bridge crate with one `extern "C"` function for each item it binds, and builds it once: calling another function of the crate later runs no Cargo command. Of the bindings, only the functions the program reaches are compiled, and the linker leaves out the Rust code that nothing else needs: a program that calls one function of `regex` is under 1 MB on macOS, not 5.
- **Simple calls are direct.** The build reads the LLVM code Rust's compiler made of each function whose parameters and result are numbers, `Bool`, `Char` or a `&str` argument. One that calls nothing, so cannot panic, has no loop and keeps nothing on the stack is called as it is, on the fiber's own stack, with no status, no panic guard and no change of stack: about 1 ns instead of 30. Rust's compiler has already inlined into it the small functions it uses. This holds in dev and release builds, whatever LLVM the C compiler of the machine has. Every other function goes through the bridge.
- **Everything is reachable.** An item whose type cannot cross is still bound, as an opaque handle with its methods, never left out. `dovy bind rust <crate>` writes the generated package to disk, to read it or to publish a curated wrapper with its own documentation; using a crate never needs it.

| Rust | Dovy |
|---|---|
| `i8` to `i64`, `u8` to `u64`, `f32`, `f64`, `bool`, `char` | The same types; `i128` and `u128` are `BigInt`; `isize` and `usize` are `Int`, checked when a value does not fit |
| `String`, `&str` | `String`; a `&str` argument borrows the Dovy string's UTF-8 bytes for the call, without a copy |
| `Vec<T>`, `&[T]`, `&mut [T]` | `List<T>`; a slice is a read-only view for the call, and `&mut [T]` is an `inout` parameter, with the rules of 15.9 |
| `[T; N]`, tuples | `Array<T, N>`, tuples |
| `Option<T>` | `T?` |
| `Result<T, E>` | `Result<T, RustError<E>>`, where `RustError<E>` holds the typed error `E` and its `Display` message; `?` works on it |
| `HashMap`, `BTreeMap`, `HashSet`, `BTreeSet` | `Map`, `Set`, converted; a view without a copy when passed by reference |
| A struct or enum that is `Copy` and whose fields cross | A `value` with its fields, or an enum with its payloads |
| Any other struct or enum, `Box<T>` | A class owning the Rust value: the value is dropped when the last Dovy reference goes away, and a type with a `close`, `shutdown` or `flush` method is also `Closeable` |
| `Arc<T>`, `Arc<Mutex<T>>`, a type that is `Send` and `Sync` | A `shared` class, usable from any fiber |
| `impl Iterator<Item = T>` | `Seq<T>` |
| `impl Fn(A) -> R`, `Box<dyn Fn(A) -> R>` | A Dovy closure `(A) -> R`, called back on the same fiber |
| `async fn`, `impl Future<Output = T>` | A function returning `T` that parks the fiber while the future is pending, woken by a waker of Dovy's scheduler |
| A trait | A Dovy trait: Rust types that implement it are bound with it, and a Dovy class may implement an object-safe Rust trait with `@Implements(rust "log::Log")`, passed as `Box<dyn Log>` |
| `T: Serialize`, `T: DeserializeOwned` | Any Dovy type that derives a serialization format (24.2), through a serde implementation the bridge generates from its fields and their annotations |

- **Safe by default.** A safe Rust function is a safe Dovy function: calling it needs no `unsafe`, because Rust's own checks hold on its side and the bridge keeps them on Dovy's. An `unsafe fn` needs `unsafe`.
- **Borrows.** A reference that a method returns from its receiver (`fn name(&self) -> &str`) is copied when it is a value, and otherwise is a view that keeps its owner alive. The bridge keeps a borrow flag on each Rust object Dovy holds, as `RefCell` does: a call taking `&mut self` while a view of the object lives fails with a message naming both, instead of breaking Rust's aliasing rule.
- **Threads.** A type that is not `Send` stays on the fiber that made it: it cannot be captured by another fiber or stored in a `shared` object (a compile error), and the fiber stays on its carrier while it holds one. Crates built on Tokio get a Tokio runtime of their own, started on its own threads at the first call that needs it; their futures are awaited from fibers like any other.
- **Panics.** A panic is caught at the bridge and becomes a failure of the calling fiber (9.6), with the panic's message and Rust's backtrace in the trace; it never unwinds through Dovy frames. A crate built with `panic = "abort"` ends the process, as it would in Rust.
- **The C ABI by hand still works.** A crate that already exports an `extern "C"` API, or a Dovy program that prefers to write one, uses `@Foreign` as for C (15.2), and Rust code can call Dovy through `@Export` and `[lib] type = "c"`.
- Status: in progress (Phase 7). Both compilers build programs for macOS, Linux, Windows, the BSDs and WebAssembly that use `[rust-dependencies]` and `[rust] version`, `dovy add --rust` and `dovy remove --rust`, with Cargo's resolution kept in `dovy.lock`. `import rust` binds functions, constants, structs, enums, methods, fields, traits, closures, iterators, collections, `&mut` parameters, `async fn`, typed errors, borrows and panics as the table says, with these differences: `i128` and `u128` are `BigInt`, `[T; N]` is a `List<T>` whose length is checked, an iterator is a `rustbridge.RustIterator<T>`, and a type that is not `Send` is checked as the program runs. Type parameters are bound at the types their bounds tell. A function or a method with others is a generic Dovy function, `largest<T>(xs: List<T>): T?`: the build finds the types the program uses it with and makes the bridge again with those instances, which `target/<profile>/rust/uses.txt` keeps for the next builds. `Int` is `i64`, a `List` a `Vec`, a `Map` a `HashMap`; a Dovy type of the program's own, or one that breaks a bound, is an error that says why. A generic type that Rust holds is a generic class made the same way, `Stack<T>`, each member at the types it is used with; an alias of the crate (`pub type Names = Stack<String>`) or of `[rust-instances]` (`kit = ["largest<i64>", "Floats = Stack<f64>"]`) is a Dovy alias of it. A parameter with a default, such as a map's hasher, keeps it. A type that only walks a generic one (`Iter<'a, K, V>`) is a `rustbridge.RustIterator` of what its `Iterator` gives, so `for (k, v) in map.iter()` works; one that gives `&mut` is not bound, since Dovy would change a copy. A type with a lifetime, with a parameter bound by a trait of its own crate (`DateTime<Tz: TimeZone>`), or that is plain data has a class or a value for each instance the crate names instead, and so has an instance Dovy cannot write (`Stack<usize>`). A function whose bridge the Rust compiler refuses is left out alone, and everything left out is listed with its reason. Once Cargo has fetched the crates, it builds them in the sandbox of 12.11: build scripts and procedural macros have no network and, on macOS, write only in the build directory. When a crate uses Tokio 1, every call enters one multi-threaded Tokio runtime, started by the first of them, so timers, sockets and `tokio::spawn` work from `async fn` and plain functions alike. A function over `T: Serialize` or `T: Deserialize` is a function over any Dovy type JSON writes and reads (24.2), with its annotations: `serde_json.to_string(order)`, `toml.from_str<Settings>(text)`. The bridge tells the serializer each struct, field name, variant and number width, so formats that need them work, and what Dovy refuses (a missing field, a constraint) is the crate's own error. `dovy bind rust regex::bytes` writes a crate's package to `bindings/bytes/` (`-o DIR`, `--as NAME`). On WebAssembly a panic is a failure too: Rust's standard library, whose compiled form for these targets ends the program instead, is compiled with the crates, about 20 seconds once per project and target, from the source `dovy` fetches with the toolchain. The standard library of `wasm32-wasip1` serves `wasm32-wasi`: files, clocks, arguments and the environment work. In a page it has no clock and no files, as Rust documents for `wasm32-unknown-unknown`; `getrandom` 0.2 and later, so `rand` and `uuid`, gives the page's random numbers. Neither has threads: an `async fn` runs to its end in the call, on Tokio's one-thread runtime when a crate uses Tokio, and `std::thread::spawn` fails. A crate that calls JavaScript through `wasm-bindgen` is an error when the program is linked. Left: functions with a `const` parameter or that change a generic argument ([decision of 2026-12-26](decisions.md)).

## 15.5 Java

### Using Java libraries

`import java "org.apache.pdfbox.pdmodel"` imports a Java package from the libraries declared in `[java-dependencies]` ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)), or from Java's own library, typed from its class files. Nobody installs a JVM, and a release has none in it unless you ask for one.

```kotlin
import java "org.apache.pdfbox" as pdf
import java "org.apache.pdfbox.text" as text

fun words(path: String): Result<String> {
    use doc = pdf.Loader.loadPDF(path)?
    return text.PDFTextStripper.new().getText(doc)
}
```

```toml
[java]                                  # needed for none of these
jdk = "25"                              # the default: dovy fetches it once; "system" uses JAVA_HOME, and a path another
mode = "native"                         # the default; "jvm" ships a Java runtime with a release
options = ["-Xmx512m"]                  # for the JVM; `native-options` for Native Image
repositories = ["https://repo.example.com/maven"]    # asked before Maven Central

[java-dependencies]
pdfbox = "org.apache.pdfbox:pdfbox:3.0.3"       # dovy add --java org.apache.pdfbox:pdfbox
geo = { path = "libs/geo.jar" }                 # dovy add --java --path libs/geo.jar
```

- **While you develop**, `dovy run`, `dovy build` and `dovy test` run the libraries in a JVM inside the program, that of the JDK `dovy` fetched, so a build takes no longer than before.
- **A release** (`dovy build --release`) compiles them ahead of time with GraalVM Native Image, with only the members the program names, into a native library in `lib/java/<program>/` beside the executable: no JVM, no warm-up, a garbage collector of its own. It takes a minute or two.
- **What a library reaches by name** (reflection, resources, proxies) Native Image can't see. Run the development build once with `DOVY_JAVA_CONFIG=java-config`: it writes what the libraries reached to that folder beside `dovy.toml`, which the next release reads. Keep it with your code. A release that misses something fails with that advice.
- **`mode = "jvm"`** is for libraries that make classes while they run: the release ships a Java runtime with only the modules they use, about 50 MB, in the same folder. The mode is the whole program's: objects of two Java heaps could not be passed to each other.

How Java's members read in Dovy:

| Java | Dovy |
|---|---|
| `new Circle(2)` | `Circle.new(2)` |
| `circle.area()`, `Math.max(1, 2)` | The same |
| A static field `LIMIT`, a public field `label` | `C.LIMIT()`; `x.label()` and `x.setLabel(v)` |
| Overloads: `append(String)`, `append(int)`, `append(int, int)` | `append`, `appendInt`, `appendInt2`: the plain name is the one with the fewest parameters, text first; the others add their types |
| A nested class `Outer.Inner` | `OuterInner` |
| `int`, `long`, `double`, `char`, `String`, `CharSequence` | `i32`, `Int`, `f64`, `Char`, `String` |
| `Integer`, `Optional<T>`, a result marked `@Nullable` | `i32?`, `T?` |
| A result that Java does not mark | Not null: a null one is a failure, and `findOrNull(...)` gives `T?` |
| `List<T>`, `Set<T>`, arrays; `Map<K, V>`; `byte[]` | `List<T>`; `Map<K, V>`; `Bytes`: copied |
| `File`, `Path`, `URI`, `URL`; `Duration`; an `InputStream` parameter | `String`; `Duration`; `Bytes` |
| An enum | A Dovy enum with its methods |
| `throws IOException` | `Result<T, JavaError>`, with the exception's `class_`, `message` and `trace`; any other exception is a failure |
| `AutoCloseable` | `Closeable`, for `use` |
| A functional interface (`Function`, `Comparator`, your own) | A Dovy function |
| Any interface `Listener` | `any IsListener` as a parameter; `Listener.new(started = { n -> ... }, finished = { ... })` gives one written in Dovy |
| A subclass | Passed where its base class is asked, and has its members; a method that returns a nearer type has a second one, `scaledAsRing` |
| A class of a package that is not imported | `JavaObject`; `Circle.cast(x)` gives a `Circle?` |
| Any object's `toString()`, `equals`, `hashCode` | The same; `print(x)` uses `toString()` |

A binding is a Dovy package over `javabridge`, written to `target/<profile>/java/`, where editors read it. What a generic class holds, such as the elements of a `PriorityQueue<E>`, is a `JavaObject`, or what the type parameter's bound says. A class called as a Dovy type that bindings use, such as `Result`, is `JavaResult`.

A Java object is released with its last Dovy reference. Any task may call Java, and what a Java thread calls back runs on that thread. A Java call holds its carrier, as a C call does (15.8). When the program ends, so does Java, without waiting for its threads or running its shutdown hooks. Programs with Java libraries are built on the system they are for, not cross-compiled, and not for WebAssembly or a chip; a library for C, Python or Java (`[lib] type`) does not carry Java libraries.

- Status: implemented, in both compilers (`tests/java_import.rs`). `[java-dependencies]` resolves with Maven's rules (parents, BOMs, exclusions, ranges, the nearest version), and `dovy.lock` pins each package with its SHA-256. The JDK of the program needs Java 24 or newer. Libraries that ask for a class loader of their own, and classes that extend a Java class in Dovy, are not supported: an interface can be written in Dovy, a subclass can't.

### Exposing Dovy to Java

A project with `[lib] type = "java"` is a library for the JVM: Java, Kotlin, Scala and every other JVM language call it as an ordinary dependency, with no JNI code, no header and no native build written by anyone.

```kotlin dovy
// dovy.toml: [lib] type = "java", and [lib.java] group = "com.acme", artifact = "textkit"
@Export
pub fun tokenize(text: String): List<String> = text.split(" ")

@Export
pub value Span(start: Int, end: Int)

@Export
pub fun widen(s: Span, by: Int): Result<Span, TextError> { ... }
```

```java
import com.acme.textkit.Textkit;
import com.acme.textkit.Span;

List<String> words = Textkit.tokenize("one import away");
Span wider = Textkit.widen(new Span(4, 9), 2);     // an Err throws TextkitException
```

- **What is built.** `dovy build` builds the C library of 15.2 (the `@Export` functions behind the C ABI, with its header) for each target in `[lib.java] targets` (by default the machine's own; a release jar lists the six desktop and server targets: Linux, macOS and Windows on x86-64 and Arm), and a jar, `target/dev/java/<artifact>-<version>.jar` (`target/release/java/` for a release build), with its `pom.xml` beside it and inside it. The jar holds the generated Java classes and each target's native library under `META-INF/native/<os>-<arch>/`, which the classes extract once into a cache directory and load on first use, so the jar is the only thing a Java project adds. `dovy publish --maven` deploys the jar and its pom to a Maven repository (Maven Central, or the one `[lib.java] repository` names), signed as Maven Central requires.
- **The Java side calls through the Foreign Function and Memory API** (`java.lang.foreign`, final since Java 22): the generated classes hold one `MethodHandle` per exported function, made by `Linker.nativeLinker()` from the library's symbols, with the struct layouts of 25.8 as `MemoryLayout`s, as `jextract` would write them, but wrapped in a typed API so that Java code never sees a `MemorySegment`. `[lib.java] release` below 22 (down to 17, where records start) generates the same Java API over JNI instead: `dovy` writes the JNI glue in C and compiles it into `lib<name>_jni` beside the native library with the target's C compiler, so the jar works on older JVMs and on Android, where the same glue is packaged as an AAR with a `.so` per Android ABI, the form the Android library target of 23.2 takes. The choice changes no line of Dovy or of the Java code that calls it.
- **Types.** `Int` and the fixed-size integers are `long`, `int`, `short` and `byte`, unsigned ones as the next wider signed type where they fit; `f64`, `f32` and `Bool` are `double`, `float` and `boolean`; `String` is `java.lang.String`, copied once as UTF-8 each way; `T?` is a nullable reference (`@Nullable`, boxed for primitives); `List<T>` is a `java.util.List<T>`, and a list of numbers is also accepted and returned as a primitive array (`long[]`, `double[]`) copied in one block; `Bytes` is `byte[]` and, for a call that only reads, a `java.nio.ByteBuffer` read in place; `Map<String, V>` is a `java.util.Map`; an exported `value` is a Java record with the same fields; an exported enum without payloads is a Java `enum`; a `Result<T, E>` returns `T` and throws `<Artifact>Exception`, a checked exception carrying the error's text and, for an exported error enum, its variant; a failure of the Dovy function throws `<Artifact>Failure`, an unchecked exception with the failure's message and Dovy's stack. Other exported classes are Java objects holding the Dovy reference, released by `close()` (`AutoCloseable`) or, failing that, by a `Cleaner` when the Java object is collected.
- **Threads.** Any Java thread, virtual threads included, may call in. The call runs on a fiber of Dovy's runtime, which starts at the first call on threads of its own, as for any C caller (15.2), so a Dovy function that parks never blocks a carrier of the JVM; the Java thread waits for the result. Calls from many Java threads run in parallel.
- **Callbacks.** An exported function may take a function type (`(String) -> Bool`); Java passes a lambda of the matching generated functional interface, called back through an upcall stub (FFM) or a cached JNI reference, on the calling fiber's carrier. The lambda may call the library again.
- **Both ways in one process.** A Dovy program that embeds a JVM with `import java` and a Java program that loads a Dovy library use the same runtime rules: one Dovy runtime per process, one JVM per process.
- **How a call crosses.** Each exported function gets a generated C wrapper, `dovy_java_<library>_<n>`, that takes one buffer holding the arguments and gives one buffer holding the result, both in the little-endian format of the `javalib` package of the standard library: numbers and `Bool` by their size, `f64` and `f32` by their bits, `String` and `Bytes` as an `i32` length then their bytes, `T?` as a flag byte then the value, `List<T>` and `Map<K, V>` as a count then the items, an exported value as its fields in order; the answer starts with its length and a status (the result, the `Err`'s text, or the failure's message and stack). So every exported type crosses with one copy each way, and the Java side needs no per-type native code: the generated classes write the arguments into a `MemorySegment`, call the wrapper through one `MethodHandle` and read the answer (`run/javalib_wire.dovy`). A parameter that has a default value is required on the Java side.
- Status: implemented. `[lib] type = "java"` with `[lib.java] group`, `artifact` and `release` (17 or newer; the group defaults to the artifact, the artifact to the package's name, the version to the package's, else `0.1.0`) builds, in both compilers, the C library of 15.2 and the jar for the host target, with the generated class of the functions, a record for each exported value, `<Artifact>Exception` for a `Result`'s `Err` and `<Artifact>Failure` for a failure, and the native library under `META-INF/native/<target>/`, extracted on first use into a cache directory named by its checksum (the system property `dovy.library.<artifact>` names a library file instead, and `dovy.cache` the cache directory). Below release 22, and for an Android target whatever the release, the classes call through JNI: one native, `<Artifact>Native.callNative(index, args, size)`, in the generated C glue `lib<name>_jni`, which links to the library, finds it beside itself (`$ORIGIN`, `@loader_path`) and makes every JNI call on the Java thread, since a Dovy function runs on one of Dovy's fibers; the jar carries both libraries, and on Android they load with `System.loadLibrary` from the app's own `lib/<abi>/` (`tests/java.rs` runs the program on JDK 21 through JNI). An exported `shared class` (a `shared` one, since Java calls from any thread) is a Java class of the same name that implements `AutoCloseable` and holds a handle: its constructor (from its header), its `pub` methods and its `pub static` functions cross, and objects of it cross in and out of every function; the glue keeps each object Java holds in a table of handles (a `shared class` per exported class), `close()` forgets it, a `java.lang.ref.Cleaner` forgets one Java no longer reaches, and a closed object throws `IllegalStateException` (methods named `close`, `handle`, `read` or `write` are refused). A function whose parameters or result are lists of `Int`, `i64`, `i32`, `i16`, `f64` or `f32` has an array form too: the same name with those parameters as `long[]`, `int[]`, `short[]`, `double[]` or `float[]`, and `<name>Array` when the result is one, copied in one block over the same wire. Numbers, `Bool`, `Char` (an `int` code point), `String`, `Bytes`, `List`, `Map`, nullable types, exported values, exported enums without payloads and `Result` cross; calls come from any Java thread, virtual threads included (`tests/java.rs`, `tests/selfhost_java.rs`). `dovy publish --maven` (both compilers) builds the release jar (`--no-build` takes it as built), makes `-sources.jar` and `-javadoc.jar` beside it, writes `.md5` and `.sha1` for each file and, with `--sign`, a detached `.asc` by `gpg` (`DOVY_MAVEN_GPG_KEY` names the key), and deploys them in Maven's layout with the artifact's `maven-metadata.xml` (its versions merged, `lastUpdated` from `SOURCE_DATE_EPOCH` when set) to `--repository`, else `[lib.java] repository`, else `~/.m2/repository`: a directory, or an HTTP repository written with PUT (Nexus, Artifactory, GitHub Packages, Reposilite), authenticated by `DOVY_MAVEN_TOKEN` (Bearer) or `DOVY_MAVEN_USERNAME` and `DOVY_MAVEN_PASSWORD` (Basic); snapshot versions are refused. Kotlin calls the generated classes as they are (`editors/gradle-android`'s tests: a Kotlin program over the JNI glue, `use { }` on an exported class). `[lib.java] targets = ["linux-x64", "linux-arm64", ...]` puts each listed target's native library (and JNI glue) in the jar beside the machine's own: the build cross-builds each other target with itself (`--target`, only the C library and its glue; dovyc takes that target's runtime from `<runtime>/<target>`), so each needs what `dovy targets` calls ready (tested with linux-arm64, its library run under qemu); a JNI glue for another system needs that system's `jni_md.h`, so macOS and Windows glue is built on those systems. A Java library that lists an Android target (`android-arm64`, `android-x64`) also gets `target/<profile>/java/<artifact>-<version>.aar`: the same classes, through JNI on every runtime, in `classes.jar`; each Android target's library and glue under `jni/arm64-v8a/` or `jni/x86_64/`; an `AndroidManifest.xml` (minimum SDK 26) and a `proguard.txt` that keeps the classes JNI binds to by name. The desktop targets stay in the jar. Every Java library also gets its Kotlin interface, `java/kotlin/<package>/<Class>.kt` beside the jar: the library's functions as Kotlin functions with Kotlin's types (`String?` where Java has only a reference, `LongArray` for the array forms) and, for a function that may fail, `kotlin.Result` holding the `<Class>Exception`; add it to the Kotlin sources that use the jar or the AAR. A parameter of a function type, `test: (String) -> Bool`, is a callback: Java passes an object of the generated functional interface `<Function><Param>` (`KeepTest`, or `<Class><Method><Param>` for a method), so a lambda; Kotlin's interface takes a Kotlin function. Its parameters and result are the types above; it is called on a thread of Dovy's while the call that passed it runs, and what it throws fails that call and is thrown again to its caller as it was. A callback is valid only during that call: called after it returns, it fails. A function type is refused as a result, a field, or a callback's own parameter. The Dovy side calls Java through one C function the classes install when they load: an upcall stub of the Foreign Function and Memory API, or the JNI glue's, which attaches Dovy's thread to the JVM as a daemon. A function that takes `Bytes` also takes a `java.nio.ByteBuffer` there, its remaining bytes: a direct buffer (read-only or not) crosses as its address and length and is read in place, once, into the `Bytes`, with no copy on the Java side, and a heap buffer is copied as a `byte[]` is; the buffer's position does not move. A callback may call its library again, functions that wait and other callbacks included: the call runs on the fiber that called Java, and what the inner callback throws goes through both.

**Maven Central** takes no PUT, but one zip of signed files, which its owner releases on [central.sonatype.com](https://central.sonatype.com):

```sh
dovy publish --maven --bundle                # writes target/release/java/<artifact>-<version>-bundle.zip
dovy publish --maven --repository central    # sends that zip, to be released on the site
```

Both sign each file with `gpg`. The second takes a user token of the site as `DOVY_MAVEN_USERNAME` and `DOVY_MAVEN_PASSWORD`, and nothing is public until its owner presses *Publish* there. Central refuses a library that does not say what it is, so both stop first when `dovy.toml` misses one of these, which every pom gets when they are given:

```toml
[package]
description = "Splits text into words"
license = "MIT OR Apache-2.0"
repository = "github.com/acme/textkit"

[lib.java]
group = "com.acme"                                  # a namespace you own on Maven Central
developers = ["Ada Lovelace <ada@acme.example>"]
```

## 15.6 C++

`import cpp "shapes.hpp" as shapes` binds a practical subset of a C++ header: classes with their methods, constructors and destructors, explicitly instantiated templates, `std::string`, `std::vector`, `std::unique_ptr` and `std::shared_ptr`. Templates in general and multiple inheritance are outside the subset; the supported route for those is a thin wrapper written in C++. clang++ reads the header, and the bindings call it through `extern "C"` shims that `dovy` writes and compiles with clang++, so nothing has to be written by hand on either side.

```kotlin dovy
import cpp "shapes.hpp" as shapes

fun area(): Result<f64> = unsafe {
    use r = shapes.Rect.create(2, 3)?    // `new geo::Rect(2, 3)`; what it throws is the `Err`
    r.scale(2)?
    Ok(r.area()?)                        // 24.0; `delete` when the block ends
}
```

- **What is bound.** The classes, structs and free functions the header itself declares, not those of the headers it includes; a namespace's names are bound without it, and two of one name in different namespaces get numbers, `Point2`. A class's public constructors become `create` (`create2` and on for overloads), its methods and static functions keep their names, and a struct with no constructor of its own gets `create()` from C++'s implicit one.
- **Objects.** A bound class is a Dovy class holding the C++ object through a `std::shared_ptr`, `Closeable` ([9.7](09-errors.md#97-deterministic-cleanup)): it lets the object go when it is closed, by `use` or `close()`, or when Dovy no longer reaches it, and `delete` runs once C++ holds no other `std::shared_ptr` of it. Using it after `close()` fails.
- **Enums.** A C++ enum, scoped or not, is a `@Layout(C)` enum with its constants' values ([10.9](10-memory.md#109-controlling-layout)): `zoo.Diet.Meat.raw` is `5`. A value C++ gives that no constant has fails the call; an enum with a constant wider than 32 bits, or two constants of one value, is left out.
- **Inheritance.** A class that others derive from publicly has a trait, `AnimalLike` for `Animal`, with `asAnimal()`. Each class deriving from it, directly or not, implements it, has its methods (called on C++'s side, so virtual functions dispatch to the derived class's), and gives `asAnimal()`, a view of the same object. A parameter that takes an `Animal` takes `any AnimalLike`, so a `Cat` can be passed. A class with several public bases implements each base's trait; a base reached twice (a diamond) is outside the subset.
- **Templates.** A class template's explicit instance, `template class Box<int>;`, is bound as `BoxInt` (its name and its arguments' words), or under the name of an alias of it, `using Label = Box<std::string>;`. A function template's explicit instance, `template double twice<double>(double);`, is `twiceDouble`. A template with no explicit instance is left out, and says to write one.
- **Callbacks.** A `std::function` parameter, by value or constant reference, takes a `shared` Dovy function: `std::function<int(int)>` is `shared (Int) -> Int` ([11.5](11-concurrency.md)), so it captures no `var` and may be called from any thread. C++ may call it during the call or keep it and call it later: the package keeps the functions C++ holds in a `shared class` per callback type, by number, and C++ releases its number when the last copy of the `std::function` goes. A callback's parameters and result are numbers, `Bool`, `std::string` (a `const std::string &` parameter too) and bound enums; a failure in it stops the program, since it cannot cross back into C++.
- **Overriding.** A class with virtual functions has `implement`: `Shape.implement(area = { 12.0 }, name = { "blob" })` makes a C++ object of a subclass the shim declares, whose overrides call the Dovy functions given. A pure virtual function must be given; the others are optional (`null`) and keep C++'s own when left out. Each public constructor gives one, `implement`, `implement2`, its parameters first. The functions follow the callbacks' rules; a class whose pure virtual function takes a type outside them, a `final` class, or one without a public constructor has none, and says why.
- **Namespaces.** `import cpp "shapes.hpp::geo" as geo` is the namespace `geo` of the header's bindings, under its C++ names: `geo.Point` is the header's `geo::Point` even when another namespace's `Point` took that name in the whole package (`geo::detail` for a nested one). The package lists each namespace's names at its end. A short name in a signature is looked up in the enclosing namespaces first, as C++ does.
- **Operators.** A C++ operator of a bound class, a member, a friend or a free function whose left operand is the class, is a named method: `+` is `add`, so `a.add(b)?` is C++'s `a + b`, and `-` is `sub`, `*` `mul`, `/` `div`, `%` `rem`, `&` `bitAnd`, `|` `bitOr`, `^` `bitXor`, `<<` `shl`, `>>` `shr`, unary `-` `neg`, `~` `bitNot`, `<` `lessThan`, `==` `equals`, `[]` `get` and `()` `call`. A second one of the same operator gets a number, `mul2`. Like the class's other methods, each is `unsafe` and gives a `Result` unless it is `noexcept`. The class implements none of the operator traits ([4.9](04-type-members.md#49-operators-on-your-own-types)), so Dovy's `a + b` and `a < b` do not call C++, and neither does generic code bounded by `Add` or `Ord`: such a call would show no `unsafe` where it is made. To have the operators, write a type of your own around the class, whose `add` calls the C++ one in `unsafe` and is right for every operand. An operator whose left operand is not a bound class (`2.0 * v`), `!=`, `>` and the others C++ derives from `<` or `==`, assignments such as `+=`, `++`, `&&` and conversions are left out, with why.
- **Ownership.** A `std::unique_ptr` parameter, by value or `&&`, gives the object to C++: the call takes it from the Dovy object, which is closed after the call. An object C++ shares (it came as a `std::shared_ptr`), or one with another open handle (a view of it as another class), cannot be given, and the call gives `Err(CppError)` with type `std::logic_error`, saying why.
- **Maps.** `std::map` and `std::unordered_map` of numbers, `bool`s, strings or enums to those or to bound classes (by value or constant reference) are `Map`s, copied across like lists.
- **Downcasts.** For a class with virtual functions and each such class it derives from, `Square.fromShape(s)` is `dynamic_cast`: the same object as a `Square`, or `null` when it is not one.
- **Types.** Integers of every width are `Int`, `float` and `double` are `f64`, `bool` is `Bool`; `std::string`, `std::string_view` and `const char*` are `String`; `std::vector` of numbers, strings or a bound class (or of `std::shared_ptr`s of one, which share the objects) is a `List`; `std::optional<T>` of a number, a `bool`, a string, an enum or a bound class is `T?`. A bound class is taken by value, by reference, by pointer or as `std::shared_ptr`, and given back by value, as `std::unique_ptr`, whose object Dovy then owns (and a `std::unique_ptr` parameter takes, see *Ownership*), or as `std::shared_ptr`, whose object Dovy shares; a null pointer given back fails the call. A bound enum crosses as its value. Strings and lists are copied across.
- **Exceptions.** A function that may throw, any not declared `noexcept`, gives a `Result` ([9.3](09-errors.md#93-result)): the shim catches what the C++ code throws, and its binding returns `Err(CppError)`, which holds its `what()` (`text`, also `message`) and its C++ type (`type`, `std::out_of_range`, empty for what is not a `std::exception`). A `noexcept` function gives its value. A constructor C++ writes implicitly and `implement` give a `Result` too; nothing unwinds through the boundary. What the shim finds itself, as a null pointer given back for an object, fails the call (a `fail`, [9.6](09-errors.md#96-bugs-fail-require-assert)).
- **Safety.** Every C++ entry point requires `unsafe` ([15.9](#159-safety-at-the-boundary)), operators included. `show()` is the text Dovy gives each class, which `print` asks for in safe code, so a C++ method of that name is `show2`.
- **What is not.** The operators named above as left out, templates without an explicit instance, variadic functions, references and pointers C++ may write through, and references returned (who owns them is not known) are left out; the package lists each with why, and using one says so.
- **Cached.** The bindings and the compiled shims are kept in `target/<profile>/cpp/` and made again only when the header or a file it includes changes. The standard library's headers it includes are read once into a precompiled header beside them, which keeps clang++'s description of the header small.
- **`dovy bind cpp shapes.hpp`** writes the package `import cpp` makes and the shims it calls to disk, in `bindings/shapes/` (`-o DIR`, `--as NAME` for the package's name, `-I DIR` for the headers it includes), to read them or to start a curated wrapper with its own documentation from; using a header never needs it.

**Status:** `import cpp` and `dovy bind cpp` are implemented in both compilers, the same bindings byte for byte (`run/cpp_import.dovy`, `run/cpp_types.dovy`, `run/cpp_callbacks.dovy`, `run/cpp_results.dovy`, `run/cpp_more.dovy`, `errors/cpp_import.dovy`, `errors/cpp_types.dovy`, `errors/cpp_callbacks.dovy`, `errors/cpp_results.dovy`, `errors/cpp_more.dovy`, `errors/cpp_operators.dovy`, the `bind/cpp` and `bind/cpptypes` fixtures of `dovyc_lays_out_the_units_of_dovy`, `dovyc_binds_a_cpp_header_as_dovy_does`), with enums, `std::shared_ptr`, explicit template instances and inheritance as traits (22 December 2026), `std::function` callbacks, virtual functions overridden from Dovy and downcasts, `Result`s for what C++ throws, `std::optional` and vectors of bound classes, operators as named methods, `std::unique_ptr` given to C++, namespaces as packages and maps, on Linux, where clang++ and libstdc++ are tested; macOS (libc++) and Windows are linked but not run here. Not yet: references and pointers C++ writes through, a callback taking or giving a bound class, and cross builds.

## 15.7 WebAssembly and JavaScript

The `wasm32-wasi` target runs Dovy on server-side WebAssembly runtimes. The `wasm32-web` target generates a JavaScript loader and TypeScript declarations so that exported functions can be called from a browser, and gives Dovy typed access to browser APIs and to JavaScript modules (`import js "./chart.js"`). The full design is in [chapter 23](23-targets-and-execution.md#235-webassembly).

## 15.8 Foreign calls and fibers

- A foreign call runs on the carrier thread's own stack, not on the fiber's, whose pages would then stay with a fiber that only waits. On Linux and macOS it is the stack the system gave the thread: a carrier's own code parks for good once the thread has started, and `main` runs on a stack of the runtime's ([9.6](09-errors.md)), so what is left of the thread's stack under those frames is free, and the C calls of every fiber the carrier runs go there. A C library that measures the depth of its calls against its thread's stack, as CPython 3.14 does, finds itself inside it, whichever fiber calls. The call site passes the arguments in slots, and a thunk of the C calling convention makes the call there. A C call made while another runs on that stack, as from a callback, runs where it is. On a thread Dovy did not start, a stack of 8 MiB is made for C at the first call. On Windows it is the same for the threads of the runtime, and the bounds in the thread block change with the stack, so that a Java virtual machine finds every callback inside them; a C call on a thread Dovy did not start runs where it is.
- A fiber is pinned to its thread for the duration of the call.
- If the call runs long, the scheduler starts a replacement carrier thread so the remaining fibers keep their parallelism; when, and how many, is in [11.11](11-concurrency.md#1111-blocking-the-thread). Status: implemented.
- A callback from foreign code into Dovy runs on the same thread, as the fiber that made the C call, on the stack the C code runs on. That fiber stays on its carrier until the callback returns, so it may park: the carrier then waits for it, and the other fibers run on another carrier. It is not preempted ([11.1](11-concurrency.md#111-fibers)) until the callback returns: the code that called it may hold a lock the runtime cannot see (a Rust `Mutex`, C's `pthread_once`), and another fiber of the same carrier that waited for it in foreign code would block the one thread that can let it go (`run/c_callback_lock.dovy`). For the same reason the carrier of a callback that parks by itself (`sleep`, `await`, a contended lock) runs no other fiber until the foreign call returns, but those that cannot run elsewhere: `main`, and a fiber that holds a foreign value bound to that thread. One of these that waits in foreign code for the same lock on that carrier can still block the program. A call from a thread Dovy did not start, such as a thread of the host program calling a C library, runs on a temporary fiber of Dovy's pool while that thread waits, even when every carrier is inside a foreign call that waits for that thread (`run/c_replacement_carrier.dovy`); the fiber may park like any other, and is freed when the call returns. A failure in a call from C ends the program, since it cannot unwind into C (15.9).
- A failure cannot unwind through C frames: when a Dovy function C called fails, the program ends with the failure and its trace.

## 15.9 Safety at the boundary

The table states the required guarantees. The current exception is the timing of the Rust `Send` check ([25.10](25-semantics.md#2510-conformance-suite)).

| Language | What the compiler can still guarantee |
|---|---|
| C, C++ | Nothing inside the call; it requires `unsafe` |
| Rust | Memory safety, through the generated bridge |
| Go | Memory safety, through the generated bridge: Go values stay in Go behind handles, and a Go panic is caught at the boundary. No data races on a Go value from Dovy: a handle stays on one fiber, unless the project declares its type safe for concurrent use |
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

## 15.10 Native Dovy libraries first

Dovy rewrites in Dovy the libraries that matter most to its users, and a program gets the rewrite without asking for it: it is faster, typed from the start, compiled into the executable with no interpreter or foreign runtime beside it, and checked by the same compiler as the rest of the program.

| Foreign library | Native Dovy library |
|---|---|
| PyTorch (`torch`, `torch.nn`, `torch.optim`, safetensors) | `tensor`, `ml`, `gpu` (chapter 14, [16.6](16-migration.md#166-libraries-and-frameworks)) |
| NumPy (`numpy`, for arrays and linear algebra) | `tensor` |
| scikit-learn (`sklearn`) | `learn` |
| psycopg, psycopg2, PyMySQL, mysqlclient, `sqlite3` | The `postgres`, `mysql` and `sqlite` drivers |
| `requests`, `httpx` | `http` |
| `re`, `regex` | `Regex` |
| `tomllib`, `tomli` | `toml` |
| `hashlib`, `hmac`, `secrets` | `crypto` |
| `base64` | `Bytes` |
| H2, and SQLite when used through `sql` | Dovy-DB in its embedded mode, whose `EmbeddedDriver` is a `sql.Driver` |

The table is kept by the packages themselves: a Dovy package says which foreign library it replaces in its manifest, and the registry lists it.

```toml
[provides]
python = { package = "python-slugify", versions = ">=8", module = "slugify", facade = "compat" }
```

`facade` is the package of its own that has the module's names (`slugs.compat` for a package named `slugs`; its root package when left out), and the names covered are those it declares `pub`. `module` is the package's name with `_` for `-` when left out, and several packages are written as a list.

- **When it applies.** A package replaces a foreign library by itself only when it is first-party or its registry entry is *verified*: the foreign library's own tests for the names it covers pass against it, run by the registry's checks. Any other package that declares `[provides]` is offered by `dovy add`, not chosen: the program chooses it by naming it, `python-slugify = { version = ">=8", native = "slugs" }`, with `slugs` among its `[dependencies]`.
- **NumPy and PyTorch are asked for.** `numpy = { native = "tensor" }` and `torch = { native = "ml" }` take Dovy's own library; without that word the Python package stays, whatever `prefer-native` says, and `dovy add --python numpy` mentions it. Programs use far more of these two packages than a facade has, and a name that goes to Python would copy arrays back and forth in the middle of a computation.
- **Python packages, not Rust crates.** A crate is compiled into the executable and typed already, with no interpreter to leave out, and a mature one is often faster than a rewrite: over a 5 MB log, the crate `regex` finds the matches of six patterns 3 to 75 times as fast as `Regex`. So `import rust "regex"` always binds the crate, and a program that wants Dovy's own library imports it by its name.
- **Adding.** `dovy add --python "scikit-learn>=1.5"` records the request as `scikit-learn = { version = ">=1.5", native = "learn" }`, and says so; `learn` is in the standard library, so `[dependencies]` needs nothing. No interpreter and no Python package is installed unless something needs it. `--no-native` installs the Python package and writes `native = false`, and so does `--typed`, whose binding is of that package. A dependency of the project that says it replaces the package, in `[provides]`, is named and not chosen.
- **Importing.** `import py "sklearn"` then binds the native package's facade, `learn.compat.sklearn`, which has the Python names in Dovy's shape (`LogisticRegression(maxIter = 200)`, `fit`, `predict`, `score`) and returns Dovy tensors. New code may as well write `import learn` directly; the facade exists so that code written against the Python API, migrated code first of all ([chapter 16](16-migration.md)), uses the native library unchanged.
- **Gaps.** When the program uses a name the native library does not cover, the compiler says which, with the warning `native-gap`, and that name alone goes to the foreign library: `dovy` installs it, and values cross without a copy (tensors and arrays through DLPack and the buffer protocol, 15.9). A program with no gap ships no interpreter for it. `native = "only"` on the dependency turns gaps into errors; `native = false` uses the foreign library everywhere, and `[package] prefer-native = false` does so for every dependency.
- **Seeing it.** `dovy tree --native` lists each foreign dependency, its native replacement, the names the program uses from it, and which of them still go to the foreign library. `dovy build --size-report` ([23.7](23-targets-and-execution.md#237-startup-and-footprint-targets)) counts what each foreign runtime still adds.
- **How the choice is made.** `import py "sklearn"`, or one of its modules such as `sklearn.linear_model`, binds the facade under the name it would have had. A name written as Python writes it (`accuracy_score`) finds the facade's (`accuracyScore`). `dovy` reads which names of the module each file takes: with none missing from the facade, the `python` package is not in the build, and nothing of `[python-dependencies]` is resolved or installed when every entry has a replacement. A file that imports the module also sees the members the facade gives to Dovy's own types, `a.T` and `a.reshape(2, -1)` on a `Tensor<f64>`. A module passed around as a value counts as a gap. A project's own package or dependency named `learn` keeps Python for that project.
- `requests` is served by `http.compat.requests`: `get`, `post`, `put`, `patch`, `delete`, `head` and `Session`, with `params`, `data`, `json` (a `JsonValue`), `headers`, `auth`, `timeout` in seconds and `allowRedirects`. What `requests` raises is the `Err` of a `Result`, a `RequestException`; `r.json()` is a `Result<JsonValue, DecodeError>`; the members of a response are `statusCode`, `ok`, `text`, `content`, `headers`, `url`, `history`, `reason` and `raiseForStatus()`.
- `httpx` is served by `http.compat.httpx`: `get`, `post`, `put`, `patch`, `delete`, `head`, `options`, `request` and `Client`, with `params`, `data`, `content`, `json`, `headers`, `auth`, `timeout` and `followRedirects`, off by default as in `httpx`; `Client` also takes `baseUrl`. A failure is an `Err` with an `HTTPError`, and `raiseForStatus()` gives the response back or an `Err` for any status outside 200 to 299. `timeout` covers a whole exchange, and none is set unless one is given. `AsyncClient` and `stream` go to Python.
- `tomllib` and `tomli` are served by `toml.compat.tomllib`: `loads`, which gives a `Result<JsonValue, DecodeError>` with dates and times as strings. `load`, which takes a Python file, goes to Python.
- `hashlib`, `hmac`, `secrets` and `base64` are served over `crypto` and `Bytes` by `crypto.compat` and `encoding.compat`. `hashlib` has `md5`, `sha1`, `sha256`, `sha384`, `sha512`, `sha3_256`, `sha3_512`, `new` and `pbkdf2_hmac`, with `update`, `digest`, `hexdigest`, `copy`, `digestSize` and `blockSize`, and a hash holds its data until the digest is asked for. `hmac` has `new`, `digest` and `compare_digest`, with the hash given by its name or as `hashlib.sha256`; `secrets` all but `SystemRandom`; `base64` the forms in 16, 32 and 64 characters, whose decoders give a `Result`. They take `Bytes` where Python takes `bytes`; other names (`sha224`, `blake2b`, `scrypt`, `b85encode`) go to Python.
- `re` (and `regex`, for what the two share) is served by `text.compat.re`, over `Regex` ([17.4](17-standard-library.md#174-strings)): `compile`, `search`, `fullmatch`, `findall`, `finditer`, `split`, `sub`, `subn`, `escape` and the flags, with `match_` for `match`, a keyword of Dovy, and `subWith` for `sub` given a function. A pattern means what it means to Python: `\d`, `\w`, `\s` and `\b` know every script unless `re.ASCII` is given, `$` also matches before a last line break, and positions count characters. `findall` of a pattern with several groups is `finditer`, since the tuples Python gives have no fixed length. There are no back-references: a match takes time linear in the text, and a pattern that has one fails when it is made, saying how to use Python's `re`.
- `numpy` is served by `tensor.compat.numpy`, and an array is a `Tensor<f64>`, so it goes to `sklearn`'s facade as it is. It has the functions that make arrays (`array`, `zeros`, `ones`, `full`, `eye`, `arange`, `linspace`, `diag`), the elementwise ones, the reductions with `axis` and `keepdims` (`sum`, `mean`, `std`, `var_`, `prod`, `median`, `max`, `min`, `argmax`, `argmin`), `cumsum`, `sort`, `argsort`, `unique`, joining and reshaping, `dot`, `matmul`, `outer`, `where_`, `allclose`, `linalg` (`inv`, `det`, `solve`, `lstsq`, `norm`, `cholesky`, `qr`, `eigh`) and `random.default_rng`. A reduction of everything is an array of no dimension, whose number `item()` gives.
- `torch`, `torch.nn`, `torch.nn.functional` and `torch.optim` are served by `ml.compat.torch`, one facade for the four. A `Tensor` of `f32` keeps the operations that made it, and `backward()` runs them back; it has the arithmetic, `matmul`, the reductions, the shapes and the activations. `nn` has `Linear`, `Conv2d`, `Embedding`, `LayerNorm`, `BatchNorm2d`, `MaxPool2d`, `Dropout`, `Flatten`, the activations, `Sequential`, the losses, and the trait `Module` for one's own, which says its `children()`; `optim` has `SGD` with momentum, `Adam` and `AdamW`. State dicts have PyTorch's names, and `save` and `load` use safetensors. Parameters are drawn from PyTorch's distributions, with other numbers.
- The drivers have facades of their own, which say so in `[provides]`: `psycopg` and `psycopg2` in `postgres`, `pymysql` and `MySQLdb` in `mysql`, `sqlite3` in `sqlite`. All are the package `sql.compat.dbapi` of the standard library, Python's DB-API over a `sql.Driver`: `connect`, `cursor`, `execute(query, params)`, `executemany`, `fetchone`, `fetchmany`, `fetchall`, `rowcount`, `lastrowid`, `description`, `commit`, `rollback`, and transactions that begin by themselves as in each module. What Python raises is the `Err` of a `Result`. A row is read by position (`row[0]`), by type (`row.value<Int>(0)`, `row.named<String>("name")`) or as a value (`row.to<User>()`).
- Status: `sklearn` is served by `learn.compat.sklearn` in both compilers: linear, ridge and logistic regression, decision trees and random forests, `KMeans`, `StandardScaler`, `MinMaxScaler`, `make_pipeline` (the steps in a list, then the model), `train_test_split` and the metrics `learn` has. `requests`, `httpx`, `re`, `regex`, `tomllib`, `tomli`, `hashlib`, `hmac`, `secrets` and `base64` are served too. So are the warning for a gap, `native` on an entry of `[python-dependencies]`, `prefer-native`, `[provides]`, and `dovy tree --native`. A value that crosses between the facade and Python crosses as any other (15.3). `dovy add --python` chooses them. `numpy`, `torch` and the database modules are served when the project names the library. Verified entries in the registry are the rest of the roadmap's row.

## 15.11 Go

```kotlin dovy
import go "strings"
import go "strconv"
import go "github.com/google/uuid"

print(strings.ToUpper("héllo"))                 // HÉLLO
match strconv.Atoi("x42") {
    Ok(n) -> print(n)
    Err(e) -> print("${e.message} (${e.type})")  // strconv.Atoi: parsing "x42": invalid syntax (*strconv.NumError)
}
let id = uuid.NewString()
```

### Adding a module

```
$ dovy add --go github.com/google/uuid
Added go github.com/google/uuid v1.6.0
  use  import go "github.com/google/uuid"
```

- Go's standard library needs no dependency: `import go "net/url"` works in any project. Any other package must belong to a module of `[go-dependencies]` ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)); the error for one that does not names the `dovy add --go` command that adds it.
- `dovy add --go <package>[@version]` asks Go which module holds the package and writes `"<module>" = "<version>"`, the newest release when no version is given. `dovy add --go --path go/mathx` adds a local module, read from its `go.mod`, as `{ path = "go/mathx" }`. `dovy remove --go <module>` takes it out.
- `import go "path"` names the package by its last element, without a `go-` prefix, a `-go` suffix, a dot and what follows it, and a major version element (`gopkg.in/yaml.v3` is `yaml`, `github.com/go-chi/chi/v5` is `chi`); `as` gives another name.

### The toolchain

- `dovy` uses the installed `go` (1.21 or newer), found from `DOVY_GO`, the `PATH`, or the usual install places (`/usr/local/go`, `~/go`, `~/sdk`, Homebrew). `[go] version = "1.23.4"` pins a release, which Go's own toolchain management downloads (`GOTOOLCHAIN`); otherwise `GOTOOLCHAIN=local`. A module that needs a newer Go fails with Go's message and a hint to pin one.
- Go code needs cgo, so a C compiler: the one `dovy` links with. For another target ([23.4](23-targets-and-execution.md#234-cross-compilation)) `GOOS` and `GOARCH` come from the target and `CC` is `clang --target=<triple>`; tested from a Linux x86-64 host for `linux-arm64` (run under qemu, callbacks from goroutines, channels and panics included) and `windows-x64-gnu` (built and linked with MinGW). The musl targets refuse `import go`: Go's C archive starts from an initializer that reads `argc` and `argv`, which musl does not pass to initializers, so the program would fail before `main`. macOS targets need Apple's SDK for cgo as for Dovy's own cross builds, so they build only where the SDK is ([23.4](23-targets-and-execution.md#234-cross-compilation)).
- Windows with the MSVC tools cannot link Go's code, and says so; the `windows-gnu` targets can. Go builds cgo code only with a MinGW-compatible GCC or clang, so its C archive holds objects and references (`libgcc`, the MinGW runtime, its stack probes and TLS model) that `link.exe` does not resolve. The way through is a DLL: `go build -buildmode=c-shared` with MinGW, an import library for it, and the DLL shipped beside the program. It is not done because it cannot be built or tested without Windows and the MSVC tools, and it would make such programs no longer one file.
- `--offline` builds with `GOPROXY=off`: Go uses only its module cache, and a module not in it fails the build with Go's message.
- Checksums of every module are `[[foreign]]` entries of kind `go` in `dovy.lock` ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)), Go's `h1:` hashes of the module and of its `go.mod`, written by the first build and given back to Go by every later one, so a module that changed on its server fails the build. An older `dovy-go.sum` is read once and moved into `dovy.lock`.
- `dovy vendor` copies the packages of the program's Go modules into `vendor/go` (`go mod vendor`, after a build of the project that writes the bridge); later builds give Go that copy with `-mod=vendor`, and use neither its module cache nor the network. Local modules of `[go-dependencies]` are read where they are, and a project of only those needs no vendoring. Deleting `vendor/go` goes back to the module cache.

### How it is built

All the Go packages a program imports, from the project and its dependencies, are compiled into **one** cgo archive, `libdovygo.a`, linked into the executable: a program has one Go runtime, one garbage collector and one scheduler, whatever number of packages it uses. Its bridge module is generated under `target/<profile>/go/`, with one `//export` function per bound function, method, field and variable. `dovy` reads each package's API from the export data of the Go compiler (`go list -export`), with the doc comments of its sources, so the bindings are exactly what Go compiled. A stamp of the Go version, the target, the modules and the files of local modules lets later builds skip Go entirely when nothing changed.

### Types across the boundary

| Go | Dovy |
|---|---|
| `bool`, `int8` ... `int64`, `uint8` ... `uint64`, `float32`, `float64`, `uintptr` | The same widths: `Bool`, `i8` ... `Int`, `u8` ... `u64`, `f32`, `f64`; `int` is `Int`, `uint` is `u64` |
| `rune` | `Char` |
| `string` | `String`, copied each way; a Go string that is not valid UTF-8 has its bad bytes replaced |
| `[]byte` | `Bytes`, copied; a parameter Go may write into is `inout Bytes`, so that what Go writes reaches the caller's bytes |
| `[]T`, `map[K]V` of the types above | `List<T>`, `Map<K, V>`, copied |
| A named type over a basic type (`time.Weekday`) | `pub type Weekday = Int`, with its methods as functions `Weekday_String(d)` |
| A `func` whose parameters and results are numbers, `Bool`, `Char`, `String`, `Bytes`, handles, or slices and maps of those, the last result maybe an `error`, the last parameter maybe variadic | A Dovy function `(A, B) -> R` (`List<T>` for `...T`), with `Result<R, golang.GoError>` for the `error`. As a parameter it is `shared` and nullable (`null` is `nil`) |
| A channel of numbers, `Bool`, `Char`, `String`, `Bytes`, handles or `struct{}` whose direction is known | `Channel<T>` (`Channel<Unit>` for `struct{}`), its values moved by a goroutine |
| A struct, pointer, interface, channel used both ways, or other value | A handle class: `uuid.UUID`, `strings.Builder`, `golang.GoValue` for types of unbound packages |
| `error` as the last result | `Result<T, golang.GoError>`, whose `message` is `Error()`, `type` the Go type (`*fs.PathError`), and `value` the error itself, for `errors.Is` and `errors.As` |
| Several results | A tuple |
| `context.Context` as the first parameter | Left out. The call gets `context.Background()`, so the Dovy deadline and cancellation request do not propagate to Go |
| `...T` | `List<T>` |

- A handle holds the Go value in a `cgo.Handle`, so Go's collector keeps it alive while Dovy holds it, and frees it when the handle is closed or dropped. A pointer, interface, map, channel or func may be `nil`, so its type is nullable. A handle stays on the fiber that has it, unless its type is declared safe for concurrent use (below). Handles of a named type are classes of the binding: methods are methods, exported struct fields are getters `Name()` and setters `setName(v)`, and `X.zero()` makes a zero value. `show()` and string templates print what `fmt.Print` prints, and `same(other)` compares two Go values with `==`.
- Package variables are functions that read them (`io.EOF()`); constants are Dovy constants.
- The bridge reads the Go source of each function it binds, and follows the functions it calls, in its own package and others, to learn what it does with a `[]byte` or a bidirectional channel. Names are matched as written and anything it cannot follow (a method called through an interface, a function value, a field that stores the slice, assembly outside `internal/bytealg`) counts as every use, so the answer errs only on the safe side; an `io.Writer`'s `Write` and `WriteAt` read their slice, as `io` requires.
- A `[]byte` parameter that Go may write into is `inout Bytes`, written `&buf` at the call; one Go only reads (`bytes.NewReader`, `bytes.Equal`, `hex.EncodeToString`) is a plain `Bytes`. Go works on a copy, and what it holds when the call returns, written or not, is copied back, even when the call returns an error (`Read` gives `n` bytes and `io.EOF`). Go cannot change the length: `append` inside Go does not grow the caller's bytes, and a copy Go keeps after the call (`bytes.NewReader`) no longer reaches them. A variadic `...byte`, a struct field and a list element stay copies.

```kotlin dovy
import go "bytes"

let data = "hello".bytes()
let reader = bytes.NewReader(data) ?? fail("nil")
var buf = Bytes.zeros(3)
print(reader.Read(&buf))   // Ok(3)
print(buf.decodeUtf8())    // hel
```

- A Dovy function given for a Go `func` parameter is a Go func value that calls it: `strings.Map({ c -> if c == 'a' { 'A' } else { c } }, "banana")` gives `"bAnAnA"`. Its type is `shared`, since Go may call it from any goroutine, so it captures only shareable values ([11.5](11-concurrency.md#115-what-may-cross-fibers)). A call on the thread of the Go call runs as the calling fiber, one from another goroutine on a fiber of Dovy's pool ([15.8](#158-foreign-calls-and-fibers)). Its `Err(e)` is the Go `error` it returns: `e.value` when the `GoError` came from Go (so `filepath.SkipDir` works), else `errors.New(e.text)`; `golang.error("text")` makes one. A failure in it becomes a Go panic, `Dovy failure: <message>`, which unwinds the Go code and, when it reached the Dovy call on the same goroutine, fails the calling fiber like any Go panic. The Dovy function stays alive while Go holds the func value, and is forgotten after Go's collector frees it (`golang.liveCallbacks()` counts them). `null` passes Go's `nil`, so func parameters are nullable: `(shared (Int) -> Int)?`, a trailing lambda included. A Go func that a function returns is a Dovy function that calls it, holding its handle until the last copy goes; calling a nil one fails. It stays on its fiber like a handle, so it is not `shared` unless `[go] concurrent` names what returns it. A func type's lists and maps are copied each way like other lists and maps, and its variadic parameter is a list: Go's `f("n", 1, 2)` reaches the Dovy function as `("n", [1, 2])`, and a variadic Go func Dovy holds is called with a list. A func type with a func parameter or result is not bound yet.
- A directional channel is a Dovy `Channel<T>`: a goroutine moves each value between the Go channel and the Dovy one. For `<-chan T` results (Go sends) and `chan<- T` parameters (Go sends on what Dovy gave), the Dovy channel receives what Go sends and is closed when Go closes its channel. For `<-chan T` parameters (Go receives) and `chan<- T` results, Go's channel gets what is sent on the Dovy channel and is closed once the Dovy channel is closed and drained. A Go channel made for a Dovy channel has its `capacity`; that goroutine holds at most one value in flight. While such a goroutine runs, a fiber waiting on its channel is not taken for a deadlock. A bidirectional `chan T` is a `Channel<T>` when Go's source only sends on it (or, for a result, on the local it returns) or only receives from it; one used both ways, or in a way the bridge cannot follow, stays a handle. Elements may be handles too (`Channel<Point>` for `chan *Point`): they are never null, since `receive()` gives null for a closed channel, so a Go nil arrives as a value whose use fails.

```kotlin dovy
import go "example.com/feed"                     // func Words() <-chan string

for w in feed.Words() {                          // ends when Go closes the channel
    print(w)
}
```
- A generic function or type is bound for the instances `[go] instantiate` of the root manifest names: `path.Name[T1, T2]`, maybe followed by `as DovyName`. Type arguments are Go types written as Go writes them: predeclared ones, the package's own, those of a package it imports or of one imported with `import go` (by its name: `time.Duration`), and slices, arrays, maps, pointers, channels and instances of those. One that Go would infer from another through its constraint's core type (`S ~[]E` given `[]int`) may be left out. The default Dovy name is the Go name and a word per type argument written (`Max_ints`, `Pair_string_int`); an instantiated type is a class with its methods and fields, used wherever the instance appears in the package's other bindings. An entry that names a package not imported, a function that is not generic or arguments that do not satisfy the constraints fails the build with the reason.

```toml
[go]
instantiate = [
    "slices.Max[[]int]",                         # slices.Max_ints(xs: List<Int>): Int
    "slices.Index[[]string] as IndexOf",         # slices.IndexOf(s: List<String>, v: String): Int
    "example.com/gn.Pair[string, int]",          # class gn.Pair_string_int
]
```

- The rest that has no Dovy form is left out, and the binding's last lines list each with why.
- The `golang` package boxes Dovy values for Go parameters of type `any` (`golang.string("x")`, `golang.int(3)`) and reads them back (`v.asString()`, `v.asInt()`, `v.goType()`).

### Panics, fibers and threads

- **A Go value stays on one fiber.** Most Go types may not be used by two goroutines at once, and Go does not check it. So a handle is not shareable ([11.5](11-concurrency.md#115-what-may-cross-fibers)), and neither is what holds one: a list or a value with a handle in it, a `Channel` of handles, a `golang.GoError`, a Go func a function returned. An `async` block, a `shared` callback, a `shared class` field or `parMap` that would take one to a second fiber is a compile error. Give the task what it needs from the value instead (`let host = u.Host()`), or make the value in the task: as for any type, a task's result may be a handle, which goes to the fiber that awaits it.
- **Types that are safe for concurrent use.** Where Go documents a type as safe for use by several goroutines, as it does for `http.Client`, `sql.DB` and `regexp.Regexp`, the root manifest says so, and its handles may then cross fibers:

```toml
[go]
concurrent = [
    "net/http.Client",                           # a type: its handles are shareable
    "example.com/gn.Pair_string_int",            # an instance of a generic type, by its Dovy name
    "example.com/geom.Scaler",                   # a function: the Go funcs it returns are `shared`
    "example.com/geom.Shape.Area",               # a method, the same
]
```

  The compiler takes the project's word for it, so this list is where to look for a race in Go code. It names Go types, not the packages' versions: read the type's documentation again after an upgrade. Closing a handle while another fiber calls it is safe: the call finishes with the value it has, or fails because the handle is closed. An entry that names a package not imported, a type or function that does not exist, a function that returns no func or a type whose values are copied fails the build with the reason.

- A Go **panic** never crosses into Dovy: every bridge function recovers it, and the calling fiber fails with `Go panic: <value>` and Go's stack, which `catchFailure` catches like any failure (9.6). A nil dereference in Go is such a panic too: Dovy's fault handler passes faults that are not stack overflows to Go's.
- A Go call is a foreign call ([15.8](#158-foreign-calls-and-fibers)): it runs on the carrier's C stack, pins the fiber for its duration, and a long one gets a replacement carrier, so fibers calling Go run in parallel. Goroutines the Go code starts run on Go's own threads and outlive the call.
- The main fiber runs on the main thread's own stack and stays there: while it is inside a Go call, a fiber it would make ready waits for that carrier. A Go call that waits on a Dovy channel fed by another fiber is made from the consumer's side (`print(feed.Sum(nums))` in `main`, the sends in an `async`), or from an `async` that `main` then awaits after its own sends.

### Go calling Dovy

A C library ([15.2](#152-c), `[lib] type = "c"`) also writes a Go package when its manifest names a Go module path:

```toml
[lib]
type = "c"
go = "example.com/mathlib"
```

`dovy build` then writes `<out>/go/<name>/`: `go.mod`, the library `lib<name>.a`, its header, and `<name>.go`, whose cgo wrappers give each `@Export` function a Go name in CamelCase without the library prefix (`mathlib_add` is `mathlib.Add`), converting strings and freeing what Dovy returned. A Go program requires the module with a `replace` to that folder and calls Dovy from any goroutine; each call runs on a fiber of Dovy's pool ([15.8](#158-foreign-calls-and-fibers)). Such a library may not itself import Go, since a process holds one Go runtime.

### Status

- Implemented, in both compilers: `import go`, `[go-dependencies]` with versions and paths, `[go] version`, `dovy add --go`, `dovy remove --go`, checksums in `dovy.lock`, `dovy vendor`, `[go] instantiate` for generic functions and types, the types, handles, errors and panics above, Dovy functions as Go funcs and nil funcs, Go funcs returned as Dovy functions, channels as `Channel<T>` (bidirectional ones by what Go's source does with them, handles as elements), `[]byte` parameters as `inout Bytes` only where Go's source may write them, handles kept on one fiber with `[go] concurrent` for the types that need not be, `--offline`, the stamp that skips Go, Go packages of C libraries, func types with lists, maps and variadic parameters, cross builds through clang (`linux-arm64` and `windows-x64-gnu` tested from Linux by `cross.rs` `go_programs_build_for_other_targets`); tested on Linux with Go 1.24 (`selfhost_go`).
- Not yet: generic functions and types used without `[go] instantiate` (Dovy generics are compiled per type, but Go's are bound before the Dovy program is checked); func types taking or returning funcs; musl targets; Windows with the MSVC tools (through a Go DLL, above).


---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
