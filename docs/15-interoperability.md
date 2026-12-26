# Interoperability: Python, Rust, Go and C

Dovy works with the code that already exists, and a library of another language is as easy to use as a Dovy package: one command adds it, one `import` uses it, with types the compiler checks. C libraries are called directly, with no glue code; Python modules are imported like Dovy packages, with a pinned interpreter shipped with the program; Rust crates are added by name and called safely, with no C layer written by anyone; Go packages are imported by their path and compiled into the program by the Go toolchain. Where Dovy has its own rewrite of a library, such as its deep-learning stack for PyTorch or `learn` for scikit-learn, the program gets the native one by itself. Dovy code can also be exported: as a Python extension module, or as C functions that C, C++, Rust or Go call.

This guide covers choosing a bridge, calling Python, Python dependencies and threads, writing Python modules in Dovy, moving Python code to Dovy, calling C (functions, headers, structs, callbacks, memory), calling Rust, calling Go and Go calling Dovy, native Dovy libraries, and the pitfalls of each, with complete programs. The C programs are part of the compiler's test suite and print what is shown. The Python programs need a Python interpreter, so they are shown with the output of a run with CPython 3.12 and are checked by the interop tests.

## Choosing a bridge

| You have | Use | Cost per call |
|---|---|---|
| A Python library (NumPy, pandas, an SDK) | `dovy add --python pandas`, then `import py "pandas"` | A Python call: microseconds; data converted or lent |
| A Rust crate | `dovy add --rust serde_json`, then `import rust "serde_json"` | A direct call, inlined in release builds |
| A library Dovy has rewritten (PyTorch, scikit-learn, psycopg, `requests`, Rust's `regex`) | The same `dovy add` and `import`: the native Dovy library is used | None: it is Dovy code |
| Python code you own and want faster or typed | `dovy migrate --from python`, function by function | None once moved |
| A Go package or module | `dovy add --go github.com/google/uuid`, then `import go "github.com/google/uuid"`; Go's standard library needs no `add` | A cgo call: tens of nanoseconds; strings and slices copied |
| A C library, or a system API | `dovy add --c sqlite3`, then `import c "sqlite3.h"`, or `@Foreign` declarations | A direct call, as from C |
| Dovy code that Python programs should use | A library with `[lib] type = "python"` and `@Export` | A Python call into native code |
| Dovy code that C, C++ or Rust should call | `@Export("name")` with C types | A direct call |
| Dovy code that Go should call | A C library with `[lib] go = "example.com/name"`: a Go package is written beside it | A cgo call |
| A Java library (planned, Phase 6) | `[java-dependencies]`, then `import java "org.apache.pdfbox.pdmodel"` | A native call: the jar is compiled ahead of time by GraalVM Native Image, with no JVM; a JNI call into a JVM inside the program only for libraries Native Image cannot compile |
| Dovy code that Java or Kotlin should call (planned, Phase 7) | A library with `[lib] type = "java"` and `@Export`: a jar over Java's Foreign Function and Memory API ([15.5](../spec/15-interop.md#155-java)) | A direct native call from the JVM |

## Calling Python

`import py "module" as name` binds a Python module, imported on first use. Values coming from Python have the type `dyn`: members, calls, indexing, operators and keyword arguments go through to Python, and `as` converts lists, tuples, sets and dicts to Dovy collections. The `python` package gives the interpreter itself: `python.eval`, `python.exec`, `python.module`.

```kotlin dovy preview
import py "math"
import py "json"
import py "statistics" as stats
import python

// A Python exception becomes an error that `?` passes on.
fun root(x: f64): Result<f64> {
    let r = math.sqrt(x)?
    return Ok(r as f64)
}

fun main() {
    print(root(16.0))
    match root(-1.0) {
        Ok(v) -> print("no error")
        Err(e) -> print("error: ${e.message}")
    }

    // Dovy collections go to Python as lists and dicts, and come back with `as`.
    let samples = [2.5, 3.0, 4.5, 4.0, 6.0]
    print(stats.mean(samples) as f64)
    print(stats.median(samples) as f64)
    let parsed = json.loads("{\"a\": 1.5, \"b\": 2}") as Map<String, f64>
    print(parsed["b"] ?? 0.0)

    // Keyword arguments, and Python's big integers.
    print(json.dumps(["b": 1, "a": 2], sort_keys = true))
    print(math.factorial(25))

    // Python iterators in a `for` loop.
    var total = 0
    for k in python.eval("range(5)").orFail("eval").toDyn() {
        total += k as Int
    }
    print(total)

    // Code given as text, and an exception with its Python type.
    python.exec("def half(n):\n    if n % 2:\n        raise ValueError(f'{n} is odd')\n    return n // 2\n").orFail("exec")
    let main = python.module("__main__").orFail("main")
    match main.invoke("half", 7) {
        Ok(v) -> print(v.toInt())
        Err(e) -> print(e.message)
    }
}
```

```text
Ok(4)
error: ValueError: math domain error
4
4
2
{"a": 2, "b": 1}
15511210043330985984000000
10
ValueError: 7 is odd
```

How values cross:

| Dovy | Python | Back with |
|---|---|---|
| `Int`, `f64`, `Bool`, `String` | `int`, `float`, `bool`, `str` | `as Int`, `as f64`, ... |
| `List<T>`, `Map<K, V>`, `Set<T>`, tuples | `list`, `dict`, `set`, `tuple` | `as List<Int>`, `as Map<String, f64>` |
| `List` of numbers, `Bytes` | Lent without a copy, through the buffer protocol | |
| A Python object | `dyn`: calls, members, indexing, operators | `.toInt()`, `.show()`, `as` |
| A Python exception | An error with `type`, `message` and `traceback` | `?`, `match` |

- A Python exception becomes an error that `?` returns, with Python's type, message and traceback. Through a bare `dyn` call with no `?`, it fails the program like any unhandled failure.
- `for` walks Python iterators and generators, and `use` enters a context manager as `with` does.
- Typed bindings come from `.pyi` stubs: their functions return `Result` with the stub's types, their classes become Dovy types with their methods, `tuple[A, B]` becomes a Dovy tuple, and the compiler checks every call.
- Fibers take turns on the interpreter (it has one lock), so Python calls from many fibers are safe; with a free-threaded Python build, they run in parallel.

### Typed NumPy

`import py "numpy" as np` works as it does for any module, with every value a `dyn`. The `python.numpy` package types NumPy instead, so the compiler checks each call and editors complete them (pandas, Polars, matplotlib, SciPy, XGBoost, LightGBM, ONNX, Hugging Face and OpenCV are typed the same way: see [Data science libraries](23-data-science-libraries.md)):

- `NdArray` wraps a `numpy.ndarray`. It has `shape`, `dtype`, `reshaped`, `t`, `astype`, `rows`, `at`, `item`, the reductions `sum`, `mean`, `max`, `min`, `std` and `argmax` (whole array or along an `axis`), the element-wise `sqrt`, `exp`, `log`, `abs`, `tanh` and `clip`, and the operators `+ - * /` (with arrays or numbers), unary `-` and `@`.
- `numpy.array(values, shape)` and `numpy.fromTensor(t)` lend Dovy's own buffer to NumPy without a copy. The array is read-only, and a later change on the Dovy side copies first, so NumPy never sees it change (`copy()` gives a writable array). `numpy.toTensor<T>(a)` brings an array back as a `Tensor` of `f64`, `f32` or `Int`, with one copy.
- `zeros`, `ones`, `full`, `eye`, `arange`, `linspace`, `random` and `randn` (seeded), `concatenate`, `stack`, `select` (NumPy's `where`, a Dovy keyword), `einsum` and `load`.
- From `numpy.linalg`: `inv`, `solve`, `det` and `svd` return a `Result`, since a singular matrix is an ordinary outcome. `norm` returns a plain number.
- Any other NumPy error, such as shapes that do not broadcast, fails the program with NumPy's own message (`numpy.add: ValueError: operands could not be broadcast together...`), as a `Tensor` does. `numpy.ready()` checks that NumPy can be imported, and `a.py` gives the array as a `dyn` for the rest of NumPy.

```kotlin dovy preview
import python.numpy
import tensor.{Tensor, matrix}

fun main() {
    // Dovy's buffer, lent to NumPy: no copy, read-only.
    var values = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
    let a = numpy.array(values, [2, 3])
    print("${a.shape} ${a.dtype} owns its data: ${a.ownsData}, writable: ${a.writable}")
    values[0] = 100.0                          // Dovy copies first: NumPy still sees 1
    print("${a.at([0, 0])} ${values[0]}")

    // Typed operators and reductions, checked by the compiler.
    let w = numpy.randn([3, 2], seed = 7)
    let y = (a @ w).tanh() * 2.0 + 1.0
    print("${y.shape} ${y.sum(axis = 1).shape} ${y.argmax().item()}")

    // Tensors cross both ways.
    let t: Tensor<f64> = matrix([[2.0, 1.0], [1.0, 3.0]])
    let x = numpy.solve(numpy.fromTensor(t), numpy.array([3.0, 5.0])).ok() ?? numpy.zeros([2])
    let back: Tensor<f64> = numpy.toTensor(x)
    let d = numpy.det(numpy.fromTensor(t)).ok() ?? 0.0
    print("${(numpy.fromTensor(back) * 10.0 + 0.5).astype("int64").toInts()} det near 5: ${d > 4.999 and d < 5.001}")
    let (u, s, vt) = numpy.svd(numpy.fromTensor(t)).ok() ?? (x, x, x)
    print("${u.shape} ${s.shape} ${vt.shape}")
    print(numpy.einsum("ij,ij->", [a, a]).item())
    print(numpy.inv(numpy.zeros([2, 2])).ok() == null)
}
```

```text
[2, 3] float64 owns its data: false, writable: false
1 100
[2, 2] [2] 0
[8, 14] det near 5: true
[2, 2] [2] [2, 2]
91
true
```

### Python dependencies

One command adds a package, with everything it needs:

```
$ dovy add --python pandas
  python   3.13.1 (pinned; none was set)
  resolve  pandas 2.2.3, numpy 2.1.3, python-dateutil 2.9.0, pytz 2024.2, tzdata 2024.2, six 1.16.0
  install  target/python/3.13 (6 wheels, from the shared cache)
  types    pandas: first-party binding python.pandas; numpy: python.numpy; others: their own types
  use      import py "pandas" as pd
```

It writes the manifest entry, pins an interpreter when the project has none, resolves with uv for every target the project builds for, locks the result with its hashes, installs the project's own environment (never the system's Python or an activated virtual environment) and makes the typed bindings. The resulting `dovy.toml`:

```toml
[python]
version = "3.13"               # a pinned interpreter that dovy downloads; "system" uses the installed one

[python-dependencies]
numpy = ">=2.0"
```

Packages are installed into a private environment of the project, pinned with their hashes in `dovy.lock`, resolved per target, and shipped next to the executable by release builds, so the program runs on a machine with no Python installed. `dovy python` runs the project's interpreter in that environment.

Imports are typed whenever any source of types exists, taken in this order: a native Dovy library that replaces the package, a first-party binding under `python.` (`import py "pandas"` selects `python.pandas` by itself), the package's own stubs or annotations, typeshed's `types-*` package, which `dovy add` adds, and stubs that `dovy add` generates by importing the package once in a sandbox. Only what none of them types is `dyn`, and `dovy check --python-types` lists it.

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

Build it with `dovy build --release`: the result is a `.so`, `.dylib` or `.pyd` that Python imports by name, for each target, Windows included. A Dovy function exported this way runs at native speed with the interpreter lock released, so Python threads calling it run in parallel.

## Moving Python code to Dovy

`dovy migrate --from python` translates Python files into Dovy, with a language model you choose as an external command, and checks each translation: the types recorded by `dovy migrate profile` while the original's tests run, the facts the analyses find (which values are shared, which may be `None`, what raises), and the original tests run against the result. Functions that cannot be translated yet stay in Python behind typed stubs, so a program can move one function at a time. `dovy migrate kit` writes the guidance a model needs, and the report compares coverage, run time and memory before and after. The [guide for Python developers](05-dovy-for-python-developers.md) maps Python's idioms to Dovy's.

## Calling C

A `@Foreign` function is a C function, called directly. Calls are `unsafe`, so a safe wrapper is written once, and the rest of the program calls the wrapper.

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

### Structs, function pointers and memory

`@Layout(C)` gives a value type the memory layout of the matching C struct, so it is passed and returned by value as C does, nested structs included. `@Convention(C)` makes a function type callable from C; a Dovy function of that type is a C function pointer. `Ptr<T>` reads and writes C memory, with `offset`, `cast`, `read` and `write`:

```kotlin dovy
import c "stdlib.h"

@Layout(C)
value Div(quot: c.Int, rem: c.Int)

// `long long`: `long` is 32 bits on Windows.
@Layout(C)
value LLDiv(quot: c.LongLong, rem: c.LongLong)

@Layout(C)
value Point(x: f64, y: f64)

@Layout(C)
value Rgb(r: u8, g: u8, b: u8)

@Layout(C)
value Segment(from: Point, to: Point, width: f32)

@Foreign
unsafe fun div(a: c.Int, b: c.Int): Div

@Foreign
unsafe fun lldiv(a: c.LongLong, b: c.LongLong): LLDiv

fun mirror(p: Point): Point = Point(p.y, p.x)

fun brighter(c: Rgb, by: u8): Rgb = Rgb(c.r + by, c.g + by, c.b + by)

// Larger than two registers: by a copy, and back through a hidden pointer.
fun longer(s: Segment, k: f64): Segment =
    Segment(s.from, Point(s.to.x * k, s.to.y * k), s.width * 2.0)

// The struct comes after every argument register is taken.
fun late(a: i64, b: i64, c: i64, d: i64, e: i64, f: i64, g: i64, p: Point, h: i64): f64 =
    f64(a + b + c + d + e + f + g + h) + p.x * 100.0 + p.y * 1000.0

fun main() {
    calls()
}

fun calls(): Unit = unsafe {
    let d = div(17, 5)
    print("div ${d.quot} ${d.rem}")
    let l = lldiv(1000000000007, 10)
    print("lldiv ${l.quot} ${l.rem}")

    let m: @Convention(C) (Point) -> Point = mirror
    let p = m(Point(1.5, -2.0))
    print("mirror ${p.x} ${p.y}")
    let b: @Convention(C) (Rgb, u8) -> Rgb = brighter
    let c = b(Rgb(10, 20, 30), 5)
    print("brighter ${c.r} ${c.g} ${c.b}")
    let g: @Convention(C) (Segment, f64) -> Segment = longer
    let s = g(Segment(Point(0.0, 0.0), Point(1.0, 2.0), 0.5), 3.0)
    print("longer ${s.to.x} ${s.to.y} ${s.width}")
    let t: @Convention(C) (i64, i64, i64, i64, i64, i64, i64, Point, i64) -> f64 = late
    print("late ${t(1, 2, 3, 4, 5, 6, 7, Point(2.0, 3.0), 8)}")

    // Through C memory.
    let mem = stdlib.calloc(4, 32) ?? return
    let q = mem.cast<Point>()
    q.offset(1).write(Point(4.0, 5.0))
    let back = q.offset(1).read()
    print("ptr ${back.x} ${back.y} ${q.read().x}")
    print("sizes ${q.offset(1).address - q.address} ${mem.cast<Rgb>().offset(1).address - mem.address} ${mem.cast<Segment>().offset(1).address - mem.address}")
    stdlib.free(mem)
}
```

```text
div 3 2
lldiv 100000000000 7
mirror -2 1.5
brighter 15 25 35
longer 3 6 1
late 3236
ptr 4 5 0
sizes 16 3 40
```

### Callbacks

A C library that calls back, such as `qsort` with its comparison function, takes a Dovy function directly. The callback may even park (sleep, wait on a channel): the C call runs on its fiber's own stack, so other fibers go on meanwhile. `@Export("name")` gives a Dovy function a C symbol, callable from C code linked into the program:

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

// Parks inside the call from C: the fiber stays on its carrier.
fun slowAscending(a: Ptr<Unit>?, b: Ptr<Unit>?): c.Int {
    sleep(1ms)
    return -descending(a, b)
}

@Export("dovy_square")
fun square(x: c.Int): c.Int = x * x

/// `values` in C memory, sorted by `order`, read back.
fun sorted(values: List<Int>, order: @Convention(C) (Ptr<Unit>?, Ptr<Unit>?) -> c.Int): List<Int> = unsafe {
    let n = values.count
    let p = stdlib.calloc(u64(n), 8) ?? return []
    let q = p.cast<i64>()
    for i in 0..<n {
        q.offset(i).write(values[i])
    }
    stdlib.qsort(p, u64(n), 8, order)
    var out: List<Int> = []
    for i in 0..<n {
        out.add(q.offset(i).read())
    }
    stdlib.free(p)
    out
}

fun main() {
    print(sorted([3, 9, 1, 7, 5], descending))
    print(sorted([3, 9, 1, 7, 5], slowAscending))

    // Four fibers, each inside qsort with a callback that parks.
    let tasks = [async { sorted([4, 2, 3], slowAscending) }, async { sorted([8, 6, 7], slowAscending) }]
    let more = [async { sorted([1, 3, 2], slowAscending) }, async { sorted([9, 0, 5], descending) }]
    for t in tasks {
        print(await t)
    }
    for t in more {
        print(await t)
    }

    // A C function's own address, called through the pointer.
    let f: @Convention(C) (c.Int) -> c.Int = stdlib.abs
    print(f.address != 0)
    print(unsafe { f(-5) })
    // A Dovy function called through its C address.
    let g: (@Convention(C) (c.Int) -> c.Int)? = square
    if g != null {
        print(unsafe { g(12) })
    }
}
```

```text
[9, 7, 5, 3, 1]
[1, 3, 5, 7, 9]
[2, 3, 4]
[6, 7, 8]
[1, 2, 3]
[9, 5, 0]
true
5
144
```

### C dependencies

```toml
[c-dependencies]
sqlite3 = { vcpkg = "sqlite3", version = "3.46", header = "sqlite3.h" }    # built for each target
zstd    = { conan = "zstd/1.5.6", header = "zstd.h" }
duckdb  = { git = "github.com/duckdb/duckdb", tag = "v1.1.3", build = "cmake", header = "duckdb.h" }
png     = { system = "libpng", install = { brew = "libpng", apt = "libpng-dev", dnf = "libpng-devel" } }
```

C libraries come from the system, vcpkg, Conan or a Git repository, for the host and for other targets, pinned in `dovy.lock`. Variadic functions (`printf`), calls from C threads into Dovy, and inline functions of headers (compiled by clang) are supported.

## Calling Rust

A crate is added by name, and its API is used with its own types:

```
$ dovy add --rust serde_json
  rust     1.100.0 (pinned toolchain; none was set)
  resolve  serde_json 1.0.133, serde 1.0.215, itoa 1.0.14, memchr 2.7.4, ryu 1.0.18
  use      import rust "serde_json" as json
```

```kotlin dovy preview
import rust "serde_json" as json

@Derive(Json)
value Point(x: f64, y: f64)

fun main(): Result<Unit> {
    let text = json.to_string(Point(1.5, -2.0))?
    println(text)
    let back = json.from_str<Point>(text)?
    println(back.x + back.y)
    return Ok(())
}
```

```
{"x":1.5,"y":-2.0}
-0.5
```

`dovy` pins a Rust toolchain of its own, resolves the crates with Cargo and builds them with Cargo, all in one static library linked into the executable. It reads each crate's public API from rustdoc and generates the bridge for exactly the functions and types the program uses, so nobody writes an `extern "C"` layer or a header. The types map as Rust programmers expect: `String` and `&str` to `String` (borrowed without a copy), `Vec<T>` and slices to `List<T>`, `Option<T>` to `T?`, `Result<T, E>` to `Result<T, RustError<E>>`, owned structs to classes that drop the Rust value with their last reference, `Send + Sync` types to `shared` classes, iterators to `Seq<T>`, closures to Dovy closures, and `async fn` to functions that park the fiber. Any Dovy type that derives a serialization format is a serde type on the Rust side, as `Point` is above.

A safe Rust function needs no `unsafe` in Dovy. A panic fails the calling fiber with Rust's message and backtrace, and a `&mut self` call on an object that a live view still borrows fails with a message instead of breaking Rust's rules. Release builds optimize across the boundary, since the Rust toolchain and Dovy's release backend share LLVM's version. The details are in [15.4](../spec/15-interop.md#154-rust).

**What works today.** The example above shows the finished design. On Linux and the BSDs, `dovy` and `dovyc` already do the following:

- They take `[rust-dependencies]` and `[rust] version`.
- `dovy add --rust` and `dovy remove --rust` add and remove crates, and Cargo's resolution is locked in `dovy.lock`.
- `import rust "crate"` and `import rust "crate::module"` bind a crate's plain functions over numbers up to 64 bits, `isize` and `usize`, `bool`, `char`, `&str`, `&String`, `String`, `()`, `Option<T>` and `Result<T, E>`.
- An error comes back as `Result<T, rustbridge.RustError>`, whose `message` is the error's `Display` text and `type` its Rust type.
- A panic fails the fiber, with the panic's message and the place in the Rust source.

Structs, methods, collections, generics, traits, closures, `async fn` and the other targets come next. The generated package in `target/<profile>/rust/` lists everything it has not bound yet, with the reason. `"system"` uses the installed toolchain. Until `dovy` downloads toolchains itself, another release is fetched with rustup when rustup is installed.

### Rust dependencies

```toml
[rust]
version = "1.100"            # a pinned toolchain that dovy downloads; "system" uses the installed one

[rust-dependencies]
serde_json = "1.0"
tokenizers = { version = "0.21", default-features = false, features = ["onig"] }
geo-index  = { git = "github.com/acme/geo-index", tag = "v0.3.0" }
```

Every crate of the graph is pinned in `dovy.lock`, built for every target the project builds for, WebAssembly included, with build scripts and procedural macros run in a sandbox without network.

## Calling Go

`import go "path"` binds a Go package. Go's standard library needs nothing more; any other module goes in `[go-dependencies]`, added with `dovy add --go`. `dovy` drives the installed Go toolchain (1.21 or newer): it compiles every Go package the program imports into one cgo archive linked into the executable, reads each package's API from Go's export data, and writes typed bindings into `target/`, so there is no cgo, C or header to write. [Calling Go](../tutorials/15-calling-go.md) is the tutorial, with programs its test runs.

```kotlin dovy
import go "strings"
import go "strconv"
import go "net/url"

fun main() {
    print(strings.Repeat("ab", 3))
    print(strings.Split("a,b,c", ","))
    match strconv.ParseFloat("2.5e3", 64) {
        Ok(x) -> print(x)
        Err(e) -> print(e.message)
    }
    match url.Parse("https://dovy.cc/docs?page=2") {
        Ok(u) -> print("${u?.Host()} ${u?.Query()?.Get("page")}")
        Err(e) -> print(e.message)
    }
}
```

```text
ababab
[a, b, c]
2500
dovy.cc 2
```

How Go's types arrive:

| Go | Dovy |
|---|---|
| `int`, `int64`, `float64`, `bool`, `uint8` ... | `Int`, `Int`, `f64`, `Bool`, `u8` ...; `uint` is `u64`, `rune` is `Char` |
| `string`, `[]byte` | `String`, `Bytes`, copied |
| `[]T`, `map[K]V` of those | `List<T>`, `Map<K, V>`, copied |
| `func F() (T, error)` | `fun F(): Result<T, golang.GoError>`; the error's `message`, its Go `type` and the error itself as `value` |
| Several results | A tuple |
| `context.Context` first | Left out: `context.Background()` is passed |
| `...T` | `List<T>` |
| `func` parameters and results | Dovy functions `shared (A) -> R`; a parameter is nullable, `null` being `nil` |
| Channels (direction from the type or from Go's source) | `Channel<T>` of those types or of handles |
| Structs, pointers, interfaces, other values | A `shared` class holding the Go value (`url.URL`, `strings.Builder`), nullable where Go allows `nil` |

- **Go values stay in Go.** A handle class holds a `cgo.Handle`, so Go's collector keeps the value while Dovy holds it, and frees it when the Dovy object goes away or `close()` is called. Methods are methods, struct fields have getters and setters (`u.Host()`, `u.setHost("x")`), `T.zero()` makes a zero value, and printing one prints what `fmt.Print` prints.
- **Errors and panics.** An `error` result is a `Result`, so `?` passes it on and `errors.Is(e.value, io.EOF())` works. A panic, a nil dereference included, fails the calling fiber with `Go panic: ...` and Go's stack; `catchFailure` catches it.
- **Fibers.** A Go call is a foreign call: it pins its fiber for the call and runs on the carrier's C stack, and a long call gets a replacement carrier, so many fibers call Go in parallel. All Go code of a program shares one Go runtime.
- **Buffers.** A `[]byte` parameter that Go writes into is `inout Bytes` (`r.Read(&buf)`); one Go only reads is a plain `Bytes` (`bytes.NewReader(data)`). The bridge decides by reading Go's source, through the functions it calls, and keeps `inout` when unsure.
- **Generics.** A generic function or type is bound for each instance `[go] instantiate` names: `"slices.Max[[]int]"` gives `slices.Max_ints(xs)`, `"slices.Index[[]string] as IndexOf"` names it, and type arguments Go infers from a constraint like `S ~[]E` may be left out.
- **What is left out.** The end of each generated binding lists what was left out and why.

### Go dependencies

```toml
[go]
version = "1.23.4"                                 # optional: pins the Go release, which Go fetches by itself
instantiate = ["slices.Max[[]int]"]                # optional: instances of generic Go functions and types

[go-dependencies]
"github.com/google/uuid" = "v1.6.0"                # from the Go module proxy
"example.com/geom"       = { path = "go/geom" }    # a module of the project
```

```
$ dovy add --go github.com/google/uuid
Added go github.com/google/uuid v1.6.0
  use  import go "github.com/google/uuid"
```

`dovy add --go <package>[@version]` finds the module holding the package and writes its version; `--path` adds a local module. Checksums go into `dovy.lock` as `[[foreign]]` entries of kind `go`: commit it, and a module that changed on its server fails the build. `dovy vendor` copies the modules into `vendor/go`, and `--offline` keeps Go off the network. A build that changes no Go file, module or Go version does not run Go at all.

### Go calling Dovy

A Dovy C library with a Go module path also writes a Go package:

```toml
[lib]
type = "c"
go = "example.com/mathlib"
```

```go
package main

import (
	"fmt"

	"example.com/mathlib"
)

func main() {
	fmt.Println(mathlib.Add(40, 2))       // an @Export("mathlib_add") Dovy function
	fmt.Println(mathlib.Greet("Gopher"))  // strings are converted, and freed
}
```

The Go program's `go.mod` requires `example.com/mathlib` with a `replace` to the `go/mathlib` folder `dovy build` wrote. Calls may come from any goroutine; each runs on a fiber of Dovy's pool.

## Native Dovy libraries first

Dovy rewrites in Dovy the libraries its users rely on most, and a program gets the rewrite without asking for it:

| You add | You get |
|---|---|
| `torch` | `tensor`, `ml` and `gpu` |
| `numpy` | `tensor` |
| `scikit-learn` | `learn` |
| psycopg, PyMySQL, the `postgres` crate | The `postgres` and `mysql` drivers |
| `requests`, `httpx`, `reqwest` | `http` |
| `re`, Rust's `regex` | `regex` |
| H2, SQLite through `sql` | Dovy-DB, embedded |

scikit-learn is served this way. Import it as you would from Python:

```kotlin dovy
import py "sklearn" as sk
import tensor.{tensor}

fun main() {
    let size = tensor([50.0, 60.0, 80.0, 110.0], [4, 1])
    let price = tensor([210.0, 250.0, 330.0, 450.0], [4])
    let model = sk.LinearRegression()
    model.fit(size, price)
    print(sk.r2_score(price, model.predict(size)))
}
```

`sk` is Dovy's own `learn` under scikit-learn's names, so this program is one executable with no Python beside it. Keyword parameters are camelCase (`max_iter` is `maxIter`), and functions work written either way.

A name `learn` does not have goes to the Python package, and the compiler says so:

```
warning: Dovy's own `sklearn` has no `SVC`: it comes from the Python package
```

You decide how far this goes, for each package or for the whole project:

```toml
[package]
name = "app"
prefer-native = true        # false: always use the Python packages

[python-dependencies]
scikit-learn = { version = ">=1.5", native = "only" }   # a missing name is an error
```

A package of your own can replace a Python one. It says so in its `dovy.toml`, and has the module's names in one of its packages:

```toml
[package]
name = "slugs"

[provides]
python = { package = "python-slugify", module = "slugify", facade = "compat" }
```

A project that depends on `slugs` then writes `python-slugify = { version = ">=8", native = "slugs" }`, and its `import py "slugify"` is `slugs.compat`.

With `native = false` a package stays in Python. `dovy tree --native` shows what goes where:

```
$ dovy tree --native
scikit-learn: `learn`, as learn.compat.sklearn
    native   KMeans, accuracy_score
    python   SVC
```

`requests` works the same way, over Dovy's own `http`:

```kotlin dovy
import py "requests"

fun main(): Result<Unit> {
    let r = requests.get("https://example.com/api", params = ["page": "2"], timeout = 5)?
    r.raiseForStatus()?
    let data = r.json()?
    print("${r.statusCode} ${data.show()}")
    return Ok(Unit)
}
```

What `requests` raises in Python is an `Err` here, so a failed request cannot be missed.

`re` runs on Dovy's `Regex`, and a pattern means what it means in Python:

```kotlin dovy
import py "re"

fun main() {
    let date = re.compile("(?P<year>\\d{4})-(?P<month>\\d\\d)")
    let m = date.search("due 2026-12") ?? return
    print("${m.group("year")} ${m.group(2)} ${m.span()}")
    print(date.sub("\\g<month>/\\1", "2026-12, 2027-01"))
    print(re.subWith("[a-z]+", "ab 12 cd") { it.group().upper() })
}
```

`match` is a keyword of Dovy, so `re.match` is `re.match_`, and `re.sub` given a function is `re.subWith`. A pattern with a back-reference (`\1` in the pattern itself) needs Python's `re`: in return, no pattern can take more than time linear in the text.

The details are in [15.10](../spec/15-interop.md#1510-native-dovy-libraries-first).

## Pitfalls

- **`unsafe` stays small.** Wrap each foreign call in a safe function that checks its inputs and turns error codes into `Result`s; keep `unsafe` out of application code, where review can find it with a search.
- **Ownership across the boundary.** Memory that C allocated is freed by C (`stdlib.free`), and a pointer into a Dovy value is valid only during the call it was passed to. Copy what you keep.
- **Strings.** `toC()` makes a NUL-terminated copy for the call; C strings that come back must be read before C frees them.
- **Python errors are values only with `?` or `match`.** A bare `dyn` call that raises fails the program, by design: handle errors where a module may raise.
- **Python is single-threaded by default.** Heavy work in Python serializes your fibers on its lock; move hot loops to Dovy, or use a free-threaded build.
- **Versions.** Pin the Python version and the packages in `dovy.toml`; error messages and behaviour change between versions (`math.sqrt(-1.0)` says "math domain error" before 3.14 and "expected a nonnegative input" since).
- **Rust types that are not `Send`** stay on the fiber that made them: the compiler refuses to store one in a `shared` object or pass it to another fiber.
- **Go values are handles.** A Go struct you get is a handle to Go's copy: setting a field changes Go's value, and two handles to one pointer see the same struct. Strings, slices and maps are copies, and a Go function that fills a `[]byte` you pass fills a copy, which comes back only through an `inout Bytes`. Handle classes cross fibers like Go values cross goroutines: a Go type that is not safe for concurrent use stays so.
- **Go needs a C toolchain.** cgo compiles with the C compiler `dovy` links with, and for another target with `clang --target`: `linux-arm64` and `windows-x64-gnu` build from Linux. Windows with the MSVC tools cannot link Go's archives, so use a `windows-gnu` target there; musl targets refuse `import go`, since musl does not pass `argc` and `argv` to the initializer that starts Go.
- **Shipping.** A release build ships the pinned interpreter and packages next to the executable; test the release build on a machine without Python before you ship.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
