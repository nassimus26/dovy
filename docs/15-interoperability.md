# Interoperability: Python, Rust, Go and C

Dovy works with the code that already exists, and a library of another language is as easy to use as a Dovy package: one command adds it, one `import` uses it, with types the compiler checks. C libraries are called directly, with no glue code; Python modules are imported like Dovy packages, with a pinned interpreter shipped with the program; Rust crates are added by name and called safely, with no C layer written by anyone; Go packages are imported by their path and compiled into the program by the Go toolchain. Where Dovy has its own rewrite of a library, such as its deep-learning stack for PyTorch or `learn` for scikit-learn, the program gets the native one by itself. Dovy code can also be exported: as a Python extension module, or as C functions that C, C++, Rust or Go call.

This guide covers choosing a bridge, calling Python, Python dependencies and threads, writing Python modules in Dovy, moving Python code to Dovy, calling C (functions, headers, structs, callbacks, memory), calling JavaScript, calling Java, calling Rust, calling Go and Go calling Dovy, native Dovy libraries, and the pitfalls of each, with complete programs. The C programs are part of the compiler's test suite and print what is shown. The Python programs need a Python interpreter, so they are shown with the output of a run with CPython 3.12 and are checked by the interop tests.

## Choosing a bridge

| You have | Use | Cost per call |
|---|---|---|
| A Python library (NumPy, pandas, an SDK) | `dovy add --python pandas`, then `import py "pandas"` | A Python call: microseconds; data converted or lent |
| A JavaScript module, in a page | `dovy add --js date-fns`, then `import js "date-fns"` | A call through the page |
| A WebAssembly component, or an edge platform's API | Its `.wit` files in the folder `wit`, then `import wit "wasi:http/types"` | A direct call; strings and lists copied |
| A WebAssembly plugin that you do not trust | The package `wasm`: `Component.open("plugin.wasm")` | Microseconds; every value copied |
| A Rust crate | `dovy add --rust serde_json`, then `import rust "serde_json"` | A direct call |
| A library Dovy has rewritten (PyTorch, scikit-learn, psycopg, `requests`, Rust's `regex`) | The same `dovy add` and `import`: the native Dovy library is used | None: it is Dovy code |
| Python code you own and want faster or typed | `dovy migrate --from python`, function by function | None once moved |
| A Go package or module | `dovy add --go github.com/google/uuid`, then `import go "github.com/google/uuid"`; Go's standard library needs no `add` | A cgo call: tens of nanoseconds; strings and slices copied |
| A C library, or a system API | `dovy add --c sqlite3`, then `import c "sqlite3.h"`, or `@Foreign` declarations | A direct call, as from C |
| Dovy code that Python programs should use | A library with `[lib] type = "python"` and `@Export` | A Python call into native code |
| Dovy code that C, C++ or Rust should call | `@Export("name")` with C types | A direct call |
| Dovy code that Go should call | A C library with `[lib] go = "example.com/name"`: a Go package is written beside it | A cgo call |
| A Java library | `dovy add --java org.apache.pdfbox:pdfbox`, then `import java "org.apache.pdfbox"` | About a microsecond; strings and lists copied |
| Dovy code that Java or Kotlin should call | A library with `[lib] type = "java"` and `@Export`: a jar over Java's Foreign Function and Memory API ([15.5](../spec/15-interop.md#155-java)) | A direct native call from the JVM |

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

`import py "numpy" as np` works as it does for any module, with every value a `dyn`. The `python.numpy` package types NumPy instead: import it by its name, or add NumPy with `dovy add --python numpy --typed`, which writes `typed = true` on its line, and `import py "numpy" as np` gives that package, with the names it lacks still taken from Python (`np.median(a.py)`). The compiler then checks each call and editors complete them (pandas, Polars, matplotlib, SciPy, XGBoost, LightGBM, ONNX, Hugging Face and OpenCV are typed the same way: see [Data science libraries](23-data-science-libraries.md)):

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
$ dovy add --python python-dateutil
Added python python-dateutil >=2.9
  python   3.13.9 (pinned; none was set)
  resolve  python-dateutil 2.9.0.post0, six 1.17.0
  install  target/python/3.13 (2 wheels)
  use      import py "dateutil"
  types    types-python-dateutil, from typeshed
```

It writes the manifest entry, pins an interpreter when the project has none, resolves and installs with [uv](https://docs.astral.sh/uv/), which `dovy` fetches once, locks each wheel with its hash, and takes the package's types. The environment is the project's own: the system's Python, an activated virtual environment and `PYTHONPATH` play no part in it. A requirement (`pandas@2.2`, `"pandas>=2.2,<3"`), `--extras sql,excel` and `--index URL` go with it, and `dovy remove --python pandas` undoes it. `installer = "pip"` in `[python]` uses pip instead. The resulting `dovy.toml`:

```toml
[python]
version = "3.13"               # a pinned interpreter that dovy downloads; "system" uses the installed one

[python-dependencies]
numpy = ">=2.0"
```

Packages are installed into a private environment of the project, pinned with their hashes in `dovy.lock`, resolved per target, and shipped next to the executable by release builds, so the program runs on a machine with no Python installed. `dovy python` runs the project's interpreter in that environment.

Imports are typed whenever a source of types exists. A stub in the project's `stubs/` directory comes first, then the package's own stubs, typeshed's `types-*` package, which `dovy add` takes by itself, and last the package's source, which `dovy` reads without running it: annotations, `bool` and `str` defaults, docstrings, and the signatures that compiled functions hold as text. What none of them types is `dyn`, as is a function whose source gives no type at all. A type read from the source of a package that does not declare itself typed may be narrower than what it accepts: `generate-stubs = false` on the dependency leaves that package untyped. The bindings under `python.` (`import python.numpy`) are typed by hand and go further.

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

A C function can say what it needs and what it gives, with the `requires` and `ensures` of any function. Dovy cannot prove what C code does, so the `ensures` is checked right after each call, and is known from there on:

```kotlin dovy
@Foreign("abs")
unsafe fun cAbs(n: c.Int): c.Int
    requires n > -1000000
    ensures result >= 0

fun root(n: c.Int): Int requires n >= 0 = Int(f64(n).sqrt())

fun main() {
    // `root` needs no check: what `cAbs` gives is at least 0.
    print(root(unsafe { cAbs(-16) }))
}
```

```text
4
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
    let p = stdlib.calloc(c.Size(n), 8) ?? return []
    let q = p.cast<i64>()
    for i in 0..<n {
        q.offset(i).write(values[i])
    }
    stdlib.qsort(p, c.Size(n), 8, order)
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

`dovy add --c` writes such a line, finds or builds the library, and prints the import to use:

```text
$ dovy add --c libpng@1.6                        # installed on this machine
$ dovy add --c sqlite3 --vcpkg                   # built by vcpkg
$ dovy add --c zstd/1.5.6                        # from Conan
$ dovy add --c --git https://github.com/madler/zlib --tag v1.3.1
```

`--header` names the header when it is not called after the library, and `dovy remove --c sqlite3` takes the library out again.

C libraries come from the system, vcpkg, Conan, a Git repository or an archive (`url`; with `build = "none"`, one that is built already), for the host and for other targets, pinned in `dovy.lock`. Variadic functions (`printf`), calls from C threads into Dovy, and inline functions of headers (compiled by clang) are supported.

### C in WebAssembly

The same program builds for a page (`--target wasm32-web`) and for WASI (`--target wasm32-wasi`), with its C libraries compiled from source and linked in. That needs C's library for WebAssembly, once: `apt install wasi-libc`, or the `sysroot` of wasi-sdk.

An address has 32 bits there, and so has C's `size_t`. Convert with the C type's own name, and the code builds everywhere:

```kotlin dovy
import c "stdlib.h"

fun main() {
    let count = 10
    unsafe {
        let p = stdlib.calloc(c.Size(count), 8) ?? fail("no memory")
        print(p.cast<i64>().offset(count - 1).read())
        stdlib.free(p)
    }
}
```

```text
0
```

## Calling JavaScript

In a page (`--target wasm32-web`), the `dom` package is the page itself, typed:

```kotlin dovy preview
import dom.{document}

fun main() {
    let title = document.createElement("h1")
    title.textContent = "Hello from Dovy"
    title.setOnclick { event -> title.textContent = "Clicked at ${event.clientX}" }
    document.body.append(title)
}
```

`import js` uses an ES module: a file of your project, or a package of npm.

```kotlin
import js "./shapes.js"
import js "date-fns" as dates

fun main() {
    print(shapes.area(2.5, 4.0))
    print(dates.isWeekend(browser.window().get("Date").construct().orFail("no date")))
}
```

```console
$ dovy add --js date-fns                          # a package of npm
$ dovy build --target wasm32-web app.dovy
```

The types come from TypeScript's declarations: `shapes.d.ts` beside the file, or those of the package. `number` is `f64`, `T | null` is `T?`, a `Promise` is waited for and gives a `Result`, a class is a class (`shapes.Shape.new("round")`), and a function you pass is called back.

<details><summary>Read more</summary>

- A module without declarations works too: its functions take any value and give a `Js`, the type of the `browser` package that holds a value of JavaScript.
- What JavaScript throws is a failure with the function's name; a rejected promise is an `Err`.
- The build copies every module the program reaches into `app.modules/`, beside `app.js`. Serve the folder as it is: no bundler is needed.
- npm resolves the packages, and `dovy.lock` pins each with its hash. Node 22 or later must be installed.
- A package with only a CommonJS build can't be loaded by a page; `dovy` says so. Many have an ES module build under another name, such as `lodash-es`.

</details>

## Calling Java

```console
$ dovy add --java org.apache.pdfbox:pdfbox
Added java pdfbox org.apache.pdfbox:pdfbox:3.0.3
  use  import java "org.apache.pdfbox"
```

```kotlin
import java "org.apache.pdfbox" as pdf
import java "org.apache.pdfbox.text" as text
import java "java.time" as time

fun words(path: String): Result<String> {
    use doc = pdf.Loader.loadPDF(path)?
    return text.PDFTextStripper.new().getText(doc)
}

fun main() {
    print(time.LocalDate.now().plusMonths(1))
    print(words("report.pdf").orFail("no text"))
}
```

You need no Java on your machine: `dovy` fetches a JDK once. While you develop, the libraries run in a JVM inside your program. `dovy build --release` compiles them with GraalVM Native Image into a library beside the executable, with no JVM; ship the folder `lib` with it.

- `Circle.new(2.0)` is Java's `new Circle(2.0)`; methods and static methods have their names.
- A method that `throws` a checked exception gives a `Result`; any other exception is a failure.
- `AutoCloseable` objects work with `use`, enums with `match`, and a Dovy function goes where Java takes a functional interface.

<details><summary>Read more</summary>

- Overloads get names of their own: `append("a")`, `appendInt(3)`. The plain name is the one with the fewest parameters.
- A result that is null where Java says nothing is a failure; `findOrNull("x")` gives `T?`.
- To write an interface in Dovy: `Listener.new(started = { name -> print(name) }, finished = { n -> n > 2 })`.
- A nested class `Outer.Inner` is `OuterInner`. A class of a package you didn't import is a `JavaObject`; `Circle.cast(x)` gives a `Circle?`.
- **A release says that a class is not found:** the library reaches it by its name. Run the development build once with `DOVY_JAVA_CONFIG=java-config`, and build the release again. Keep the folder with your code.
- **A library that makes classes while it runs** needs a JVM in the release too: `mode = "jvm"` under `[java]` in `dovy.toml` ships a small one.
- A jar of your own: `dovy add --java --path libs/geo.jar`. Another repository: `repositories = ["https://..."]` under `[java]`.
- `jdk = "system"` under `[java]` uses the JDK of `JAVA_HOME`, Java 24 or newer; a release then needs GraalVM there.

All the rules: [Using Java libraries](../spec/15-interop.md#using-java-libraries).

</details>

## Calling Rust

A crate is added by name (`dovy add --rust serde_json`), and its API is used with its own types:

```toml
[rust]
version = "system"

[rust-dependencies]
regex = "1"
serde_json = "1"

[rust-instances]
serde_json = ["parseJson = from_str<Value>"]
```

```kotlin dovy preview
import rust "regex"
import rust "serde_json" as json

fun main(): Result<Unit> {
    // A Rust struct is a class: its methods, its borrows, its errors.
    let link = regex.Regex.new("(\\w+)://([^/ ]+)")?
    let text = "See https://dovy.cc/docs and http://localhost."
    print(link.find(text)?.as_str() ?? "none")
    print(link.replace_all(text, "<\$2>"))

    // `from_str<Value>`, listed in [rust-instances].
    let doc = json.parseJson("{\"name\": \"dovy\", \"stars\": [1, 2, 3]}")?
    print(doc.get("name")?.as_str() ?? "none")
    print(doc.get("stars")?.as_array()?.count ?? 0)

    match json.parseJson("{oops}") {
        Ok(v) -> print(v)
        Err(e) -> print("line ${e.error.line()}: ${e.message}")
    }
    return Ok(())
}
```

```
https://dovy.cc
See <dovy.cc>/docs and <localhost.>
dovy
3
line 1: key must be a string at line 1 column 2
```

`dovy` resolves the crates with Cargo and builds them with Cargo, all in one static library linked into the executable. It reads each crate's public API from rustdoc and writes the bridge, so nobody writes an `extern "C"` layer or a header. It works on macOS, Linux and the BSDs, with `dovy` and `dovyc` alike.

| Rust | Dovy |
|---|---|
| Numbers, `bool`, `char` | The same types; `usize` and `isize` are `Int`, checked when a value does not fit; `i128` and `u128` are `BigInt` |
| `&str`, `String`, `Path` | `String` |
| `Vec<T>`, `&[T]`, `[T; N]`, `VecDeque`, tuples | `List<T>`, tuples |
| `HashMap`, `BTreeMap`, `HashSet`, `BTreeSet` | `Map`, `Set` |
| `&mut` of one of these | An `inout` parameter |
| `Option<T>`, `Result<T, E>` | `T?`, `Result<T, RustError<E>>` |
| A `struct` or `enum` that is `Copy`, or only data that crosses | A `value` or an `enum` |
| Any other type | A class with its methods, fields and constants, which drops the Rust value with its last reference |
| `Display`, `PartialEq`, `Ord`, `Clone` | `show`, `==`, the comparisons, `clone()` |
| An iterator | A `RustIterator<T>`, used in `for` |
| `Fn`, `FnMut`, `Box<dyn Fn>`, `fn` items | A Dovy function; a `shared` one when Rust may keep it |
| A trait | A Dovy trait: a Dovy class may implement it and be passed as `&dyn Trait` or `impl Trait` |
| `async fn` | A function that parks the fiber until the future is ready; crates on Tokio find its runtime started |

- **Errors.** `RustError<E>` has the error's `Display` text in `message`, its Rust type in `type` and the error itself in `error`, with its own methods.
- **Panics** fail the calling fiber, with the panic's message and the place in the Rust source.
- **Borrows are checked.** What Rust borrows stays alive as long as what borrows it. Changing an object while a view of it is held fails with a message, as does using one that was given away to Rust.
- **Threads.** A type that is `Send` and `Sync` is a `shared` class. One that is not `Send` stays on the thread that made it.
- **serde.** A function over `T: Serialize` or `T: Deserialize` takes any Dovy type that JSON writes and reads: `serde_json.to_string(order)`, `toml.from_str<Settings>(text)`. `@Name`, `@Skip`, `@Naming`, `@Strict` and the constraints hold, and an error is the crate's own, with its line and column.
- **Generic functions and methods** are generic in Dovy too: `kit.largest([3, 9])`, `kit.parsed<Int>("41")`. The build makes them for the types you use: numbers, text, collections of them and the crate's own types. A new type runs Cargo once, for a few seconds. Bounds such as `AsRef<str>`, `Into<T>`, `IntoIterator` and `Fn` become the Dovy type that fits.
- **Generic types** are generic classes: `indexmap.IndexMap<String, Int>.new()`, `kit.Stack<Float>.new()`. A Rust alias, `pub type Names = Stack<String>`, is that same type under another name. A type whose parameter needs a trait of its own crate, such as `DateTime<Tz>` of `chrono`, has a class for each instance instead: `DateTime_Utc`.
- **Names of your own** go in `[rust-instances]`: `"Floats = Stack<f64>"` names a type `Floats`. A function listed there, `"largest<i64>"`, gets a name of its own, `largest_i64`.

The generated package, in `target/<profile>/rust/`, ends with the list of what it leaves out, with the reason for each item; `dovy bind rust regex::bytes` writes it to `bindings/bytes/`, to read it or to start a wrapper from.

### The Rust toolchain

Rust does not have to be installed. `[rust] version = "1.100"` asks for a release: the installed Rust is used when it is that one, else `dovy` downloads it from Rust's own server, once, into `~/.dovy/cache/rust`, with the standard library of the target. Every archive is checked, and `dovy.lock` pins the exact release for every machine. Nothing else on the machine changes. `"system"` uses the installed Rust, and with no `[rust]` table the installed one is used when there is one. `RUSTUP_DIST_SERVER` names a mirror, as for rustup.

`dovy build --target linux-x64-musl` builds the crates for that target too, and gives the C compiler of the target to the build scripts that compile C.

### In WebAssembly

The same `import rust` works with `--target wasm32-web` and `--target wasm32-wasi`, panics included: they fail the calling fiber, and the program goes on. The first build of a project takes about 20 seconds more, because Rust's own standard library is compiled with the crates.

| | In a page (`wasm32-web`) | Under WASI (`wasm32-wasi`) |
| --- | --- | --- |
| Files, clock, environment of Rust's `std` | None: they give an error or panic | Yes |
| Random numbers (`rand`, `uuid`) | Yes; `uuid` needs its feature `rng-getrandom` | Yes |
| `async fn`, Tokio | Runs to its end in the call; no timers | Runs to its end in the call, with timers |
| Threads of Rust | None | None |

For the time in a page, call Dovy's own `Instant.now()` and pass it to the crate. A crate that calls the page itself, through `web-sys` or `js-sys`, cannot be linked; use [`import js`](#calling-javascript) or the package `dom` for that.

### Rust dependencies

```toml
[rust]
version = "1.100"            # a pinned toolchain that dovy downloads; "system" uses the installed one

[rust-dependencies]
serde_json = "1.0"
tokenizers = { version = "0.21", default-features = false, features = ["onig"] }
geo-index  = { git = "github.com/acme/geo-index", tag = "v0.3.0" }
```

Every crate of the graph is pinned in `dovy.lock`, those whose code the program holds are in its bill of materials with their licences, built for every target the project builds for, WebAssembly included, with build scripts and procedural macros run in a sandbox without network.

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
| `func` parameters and results | Dovy functions `(A) -> R`; a parameter is `shared` and nullable, `null` being `nil` |
| Channels (direction from the type or from Go's source) | `Channel<T>` of those types or of handles |
| Structs, pointers, interfaces, other values | A handle class holding the Go value (`url.URL`, `strings.Builder`), nullable where Go allows `nil` |

- **Go values stay in Go.** A handle class holds a `cgo.Handle`, so Go's collector keeps the value while Dovy holds it, and frees it when the Dovy object goes away or `close()` is called. Methods are methods, struct fields have getters and setters (`u.Host()`, `u.setHost("x")`), `T.zero()` makes a zero value, and printing one prints what `fmt.Print` prints.
- **One fiber.** Most Go types may not be used by two goroutines at once, so a Go value stays on the fiber that has it: capturing one in `async`, in a `shared` lambda or in a list that crosses fibers is a compile error. Read what the task needs first (`let host = u.Host()`), or make the value inside the task, which may return it. For a type Go documents as safe for concurrent use, name it in `[go] concurrent`.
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
concurrent = ["net/http.Client"]                   # optional: types safe for concurrent use, whose values may cross fibers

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

## WebAssembly components

A component is a WebAssembly program that says, in a language of its own named WIT, what it needs and what it gives. Programs in Rust, Go, Python or Dovy call each other through it, and edge platforms and plugin hosts run them. `import wit` uses an interface, and `@Export` gives one:

```kotlin
import wit "wasi:http/types"

@Export("wasi:http/incoming-handler#handle")
pub fun handle(request: types.IncomingRequest, out: types.ResponseOutparam) {
    let response = types.OutgoingResponse.new(types.Fields.new())
    let body = response.body().orFail("a new response has a body")
    types.ResponseOutparam.set(out, Ok(response))
    let stream = body.write().orFail("a new body has a stream")
    _ = stream.blockingWriteAndFlush("hello from ${request.pathWithQuery() ?? "/"}\n".bytes())
    stream.close()
    _ = types.OutgoingBody.finish(body, null)
}

fun main() {}
```

```console
$ dovy build --target wasm32-wasi -o hello.wasm .
$ wasmtime serve -S cli hello.wasm
$ curl http://localhost:8080/abc
hello from /abc
```

The interfaces of WASI 0.2 come with `dovy`: files, clocks, random numbers, sockets, HTTP. For others, put their `.wit` files into the project's `wit` folder.

<details><summary>Read more</summary>

- To call another component, import its interface and join the two programs with a tool such as `wac plug app.wasm --plug shapes.wasm -o whole.wasm`.
- A record is a `value`, a variant an `enum`, a `result` a `Result`, a resource a class with `close()`. Names are written as in Dovy: `path-with-query` is `pathWithQuery`. The [whole table](https://dovy.cc/spec/23-targets-and-execution.html) is in the specification.
- A program that listens on its own needs no interface: `net` and `http` work under WASI too, where the host allows it: `wasmtime run -S inherit-network,allow-ip-name-lookup app.wasm`.
- An interface is given whole. `dovy` names the functions that are missing, and you can't yet give one that defines a resource.

</details>

### Running a component in your program

The package `wasm` runs components that you do not trust: plugins of your users, or rules in another language. They have no files, no network and no clock unless you grant them, and a component that never ends is stopped:

```kotlin
import wasm.{Component, Host, Limits, Value}

fun main(): Result<Unit> {
    let host = Host()
    host.define("demo:plugin/log", "write", "func(text: string)") { args ->
        print("plugin: ${args[0].asString() ?? ""}")
        null
    }

    let plugin = Component.open("plugin.wasm")?
    use p = plugin.start(host, limits = Limits(time = 50ms, memory = 16_000_000))?
    match p.call("greet", [Value.String("Ada")]) {
        Ok(answer) -> print(answer?.asString() ?? "")
        Err(e)     -> print("${e.problem}: ${e.message}")
    }
    return Ok(())
}
```

<details><summary>Read more</summary>

- `plugin.exports` and `plugin.imports` list the functions with their types: `greet: func(name: string) -> string`.
- `e.problem` says what stopped it: `Time`, `Memory`, `Stack`, `Output`, `Trap` or `Exit`. Your program goes on. The instance is finished: start another, which takes less than a millisecond.
- To give it a folder, an environment or an output, pass `wasi = Wasi(folders = [Folder("data", "/data", writable = true)], stdout = { b -> ... })`. It reaches nothing outside the folder.
- Loading compiles the component, in about 0.1 s for one of 1.5 MB. A small file made to take minutes is an `Err` at once.
- For a component whose maker you trust, `Component.open("plugin.wasm", optimized = true)` compiles for ten times longer, and its loops run about twice as fast. Keep `plugin.compiled()?` in a file and load it with `unsafe { Component.restore(code) }?`, in milliseconds. It runs as it is, so nobody else may be able to write that file.
- The type given to `define` is the one that `plugin.imports` shows. If the component needs another, `start` is an `Err` that shows both.
- Instances run in parallel, each with its own memory. Your functions may wait for a database or the network.
- The first build downloads the engine, Wasmtime, which adds about 30 MB to the program.
- For rules written in Dovy that change while the program runs, see [scripts](26-scripting-and-hosting.md#scripts-in-your-program), which need no build, or [build one as a component](26-scripting-and-hosting.md#scripts-built-ahead).

</details>

## Calling Dovy from Java and Kotlin

A project with `[lib] type = "java"` builds a jar that Java and Kotlin use as any other. Its `@Export` functions are static methods, an exported `value` is a record, and a function type takes a lambda.

```toml
[package]
name = "textkit"
version = "1.0.0"

[lib]
type = "java"

[lib.java]
group = "com.acme"
artifact = "textkit"
```

```kotlin dovy
@Export
pub fun keep(words: List<String>, test: (String) -> Bool): List<String> = words.filter(test)

@Export
pub fun length(word: String): Int = word.count
```

`dovy build --release` writes `target/release/java/textkit-1.0.0.jar`, which holds the classes and the native library:

```java
List<String> longer = Textkit.keep(List.of("a", "bb"), w -> Textkit.length(w) > 1);   // [bb]
```

- An `Err` is thrown as `TextkitException`, a failure as `TextkitFailure`; what a lambda throws comes back to its caller.
- Any Java thread may call, virtual ones included, and a lambda may call the library again.
- `release = 17` under `[lib.java]` serves Java 17 to 21 and Android; without it the jar needs Java 22.

`dovy publish --maven` puts the jar, its sources and its Javadoc in your local Maven repository, or in the one `--repository` names.

<details>
<summary>Publishing on Maven Central</summary>

Say what the library is; Central refuses one without these:

```toml
[package]
description = "Splits text into words"
license = "MIT"
repository = "github.com/acme/textkit"

[lib.java]
group = "com.acme"                                  # a namespace you own there
developers = ["Ada Lovelace <ada@acme.example>"]
```

Then `dovy publish --maven --bundle` writes one zip of the files signed with `gpg`, to upload yourself, and `dovy publish --maven --repository central` sends it, with a user token in `DOVY_MAVEN_USERNAME` and `DOVY_MAVEN_PASSWORD`. Nothing is public until you press *Publish* on [central.sonatype.com](https://central.sonatype.com).

</details>

More: [Exposing Dovy to Java](../spec/15-interop.md#exposing-dovy-to-java).

## Native Dovy libraries first

Dovy rewrites in Dovy the libraries its users rely on most. A program gets most of them without asking, and the largest ones with a word in `dovy.toml`:

| You import | You get | How |
|---|---|---|
| `sklearn` | `learn` | By itself |
| `requests`, `httpx` | `http` | By itself |
| `re`, `regex` | `Regex` | By itself |
| `tomllib`, `hashlib`, `hmac`, `secrets`, `base64` | `toml`, `crypto`, `Bytes` | By itself |
| `numpy` | `tensor` | `numpy = { native = "tensor" }` |
| `torch` | `ml` | `torch = { native = "ml" }` |
| `psycopg`, `psycopg2` | The `postgres` driver | `psycopg = { native = "postgres" }` |
| `pymysql`, `MySQLdb` | The `mysql` driver | `pymysql = { native = "mysql" }` |
| `sqlite3` | The `sqlite` driver | `sqlite3 = { native = "sqlite" }` |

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

`dovy add --python` writes this for you, and installs nothing:

```text
$ dovy add --python scikit-learn
Added python scikit-learn, served by Dovy's own learn
  native   learn.compat.sklearn; the Python package is installed only for a name it lacks
  use      import py "sklearn"
           `--no-native` takes the Python package instead
```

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
import http.{Response, Router, Server}

fun main(): Result<Unit> {
    let router = Router().get("/api") { req -> Response.jsonText("{\"page\":${req.queryParam("page") ?? "1"}}") }
    let server = Server(host = "127.0.0.1", port = 0).bind()?
    let serving = async { server.serve(router) }

    let r = requests.get("http://127.0.0.1:${server.port}/api", params = ["page": "2"], timeout = 5)?
    r.raiseForStatus()?
    let data = r.json()?
    print("${r.statusCode} ${data.show()}")

    server.close()
    let _ = await serving
    return Ok(Unit)
}
```

```text
200 {"page":2}
```

What `requests` raises in Python is an `Err` here, so a failed request cannot be missed. `httpx` runs on `http` too, with `httpx.Client(baseUrl = "...")` and redirects followed only when asked (`followRedirects = true`), and `tomllib.loads` runs on `toml`. `hashlib`, `hmac`, `secrets` and `base64` run on `crypto`: `hashlib.sha256(data).hexdigest()` and `hmac.new(key, data, hashlib.sha256)` need no Python, and `base64.b64decode(text)` gives a `Result`.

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

### NumPy and PyTorch

A program that uses all of NumPy or PyTorch keeps the Python package. One that uses the core of them can run without Python, when you say so:

```toml
[python-dependencies]
numpy = { native = "tensor" }
torch = { native = "ml" }
```

```kotlin
import py "numpy" as np

fun main() {
    let a = np.array([[4, 1], [1, 3]])
    print(np.linalg.solve(a, np.array([1, 2])))     // Tensor[2]([0.09090909090909091, 0.6363636363636364])
    print(a.T @ a[0])                               // Tensor[2]([17, 7])
}
```

An array is a `Tensor<f64>`, with NumPy's members on it. PyTorch's tensors remember how they were made, so a training loop reads as it does in Python:

```kotlin
import py "torch"
import py "torch.nn" as nn
import py "torch.nn.functional" as F
import py "torch.optim" as optim

fun main() {
    let x = torch.tensor([[0, 0], [0, 1], [1, 0], [1, 1]])
    let y = torch.tensor([[0], [1], [1], [0]])
    let model = nn.Sequential(nn.Linear(2, 16), nn.Tanh(), nn.Linear(16, 1))
    let optimizer = optim.Adam(model.parameters(), lr = 0.02)
    for _ in 0..<500 {
        let loss = F.mse_loss(model.forward(x), y)
        optimizer.zeroGrad()
        loss.backward()
        optimizer.step()
    }
    print(model.forward(x))
}
```

`model(x)` is written `model.forward(x)`, and members have Dovy's shape, `zeroGrad` for `zero_grad`. A seed gives the same run each time, with numbers other than Python's.

### Databases

The drivers have the names of Python's modules. Add the driver with `dovy add postgres`, then name it on the module's line:

```toml
[python-dependencies]
psycopg = { native = "postgres" }
```

```kotlin
import py "psycopg"

fun total(url: String): Result<Int> {
    use conn = psycopg.connect(url)?
    let cur = conn.cursor()
    cur.execute("insert into orders (item, price) values (%s, %s)", ("pen", 3))?
    conn.commit()?
    let sum = conn.execute("select sum(price) from orders", ())?
    let row = sum.fetchone() ?? return Ok(0)
    return Ok(row.value<Int>(0)?)
}
```

Each statement gives a `Result`, and takes its parameters every time, `()` when it has none.

The details are in [15.10](../spec/15-interop.md#1510-native-dovy-libraries-first).

## Pitfalls

- **`unsafe` stays small.** Wrap each foreign call in a safe function that checks its inputs and turns error codes into `Result`s; keep `unsafe` out of application code, where review can find it with a search.
- **Ownership across the boundary.** Memory that C allocated is freed by C (`stdlib.free`), and a pointer into a Dovy value is valid only during the call it was passed to. Copy what you keep.
- **Strings.** `toC()` makes a NUL-terminated copy for the call; C strings that come back must be read before C frees them.
- **Python errors are values only with `?` or `match`.** A bare `dyn` call that raises fails the program, by design: handle errors where a module may raise.
- **Python is single-threaded by default.** Heavy work in Python serializes your fibers on its lock; move hot loops to Dovy, or use a free-threaded build.
- **Versions.** Pin the Python version and the packages in `dovy.toml`; error messages and behaviour change between versions (`math.sqrt(-1.0)` says "math domain error" before 3.14 and "expected a nonnegative input" since).
- **Rust types that are not `Send`** stay on the thread that made them: the compiler refuses to store one in a `shared` object or pass it to another fiber, and a call from another thread fails with a message.
- **Go values are handles.** A Go struct you get is a handle to Go's copy: setting a field changes Go's value, and two handles to one pointer see the same struct. Strings, slices and maps are copies, and a Go function that fills a `[]byte` you pass fills a copy, which comes back only through an `inout Bytes`. Handle classes cross fibers like Go values cross goroutines: a Go type that is not safe for concurrent use stays so.
- **Go needs a C toolchain.** cgo compiles with the C compiler `dovy` links with, and for another target with `clang --target`: `linux-arm64` and `windows-x64-gnu` build from Linux. Windows with the MSVC tools cannot link Go's archives, so use a `windows-gnu` target there; musl targets refuse `import go`, since musl does not pass `argc` and `argv` to the initializer that starts Go.
- **Shipping.** A release build ships the pinned interpreter and packages next to the executable; test the release build on a machine without Python before you ship.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
