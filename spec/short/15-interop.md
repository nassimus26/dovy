# 15. Short versions

## Intro

Use a library written in C, C++, Python, Rust or Go from Dovy, or call Dovy from another language.

## 15.1

One command adds a library, and one import uses it. Its types are known to the compiler and to the editor.

| Language | Add it | Use it |
|---|---|---|
| C | `dovy add --c sqlite3` | `import c "sqlite3.h"` |
| Python | `dovy add --python pandas` | `import py "pandas"` |
| Rust | `dovy add --rust serde_json` | `import rust "serde_json"` |
| Go | `dovy add --go PACKAGE` | `import go "net/url"` |

Java libraries are added the same way: `dovy add --java org.apache.pdfbox:pdfbox`, then `import java "org.apache.pdfbox"`.

## 15.2

{example}

`import c` reads the header and gives you its functions, structs and constants. The library to link is named in `dovy.toml`.

- A pointer may be null, so check it, unless the header says it never is.
- A call to C goes in an `unsafe` block, because the compiler cannot check the C code.

## 15.3

{example}

## Adding a package in one step

{example}

The command downloads the package from PyPI, records its exact version, and finds its types. Each project has its own Python environment, separate from the one of your system.

## Typed imports

`import py` uses the types of the package when it has some, and otherwise finds what it can in its source. Without any type, values are `dyn` and are checked while the program runs.

## Calling Python

| Python | Dovy |
|---|---|
| `int`, `float`, `str`, `bool` | `Int`, `f64`, `String`, `Bool` |
| `None` | `null` |
| `list`, `dict` | `dyn`, or `List` and `Map` with `as` |
| An exception | `Err(PyError)` |
| `with` | `use` |
| A NumPy array | The same memory, with no copy |

## Exposing Dovy to Python

Write the slow part of a Python program in Dovy, and import it like any module:

{example}

{example}

Mark each function with `@Export`. A `Result` becomes a value or a Python exception.

## The interpreter lock

Python runs on its own thread, so a slow Python call never blocks your other fibers.

## 15.4

{example}

{example}

A Rust library is called with its own types, and nobody writes C in between.

## Adding a crate

`dovy add --rust NAME` adds the crate. Dovy downloads the Rust tools it needs into its own cache, so nothing is installed on your system.

## Generated bindings

Dovy reads the public API of the crate and gives you a normal package, with its types, methods and documentation. What cannot be converted stays usable, as an object with its methods.

## Using Java libraries

{example}

{example}

You need no Java on your machine: `dovy` fetches what it uses. A release compiles the library into native code, with no JVM; `mode = "jvm"` ships a small Java runtime instead, for the few libraries that need one. A method's checked exceptions are `Result` errors, and a Dovy function goes where Java takes a functional interface.

## Exposing Dovy to Java

A project with `[lib] type = "java"` gives a jar that Java and Kotlin use like any other:

{example}

{example}

## 15.6

{example}

`import cpp` binds the classes, methods and functions of a C++ header, with `std::string`, `std::vector` and the smart pointers. A C++ operator is a named method: `a.add(b)` for `a + b`. A C++ object is freed when you close it, or when nothing uses it any more.

## 15.7

Dovy also compiles to WebAssembly, for a server or for a browser. In a browser, the `dom` package reaches the page, `import js "chart.js"` uses a JavaScript package, and JavaScript can call your functions. See [chapter 23](23-targets-and-execution.md).

## 15.8

A call to another language holds one OS thread. If it is long, the other fibers move to another thread and go on. A failure in Dovy code called from C ends the program: it cannot cross the C code.

## 15.9

What stays safe when you call another language:

| Language | Guarantee |
|---|---|
| C, C++ | None inside the call: it needs `unsafe` |
| Rust, Go | Memory safety |
| Python, Java | Memory safety; types are checked when they are not known before |

## Views of the same memory

A list or a tensor is passed to another language without a copy.

- By default, the other side can only read it.
- With `inout`, it can write into it, during the call only.
- On a GPU, the data is kept until the operation ends.

## 15.10

Some well-known libraries have a version written in Dovy. It is faster, and needs no Python or other language beside your program.

| Library | In Dovy |
|---|---|
| NumPy | `tensor` |
| PyTorch | `tensor`, `ml`, `gpu` |
| scikit-learn | `learn` |
| `requests`, `httpx` | `http` |
| psycopg, PyMySQL | The `postgres` and `mysql` drivers |

## Adding a module

{example}

`dovy add --go PACKAGE` adds a Go module. The standard library of Go needs nothing: `import go "net/url"` works at once.

## The toolchain

You need Go 1.21 or newer, and a C compiler. `dovy vendor` keeps a copy of the modules, to build without a network.

## How it is built

All the Go packages of a program go into one library, linked into your executable, with a single Go runtime.

## Types across the boundary

| Go | Dovy |
|---|---|
| `int`, `float64`, `bool` | `Int`, `f64`, `Bool` |
| `string` | `String`, copied |
| `[]byte` | `Bytes`, copied |
| `[]T`, `map[K]V` | `List<T>`, `Map<K, V>`, copied |

## Panics, fibers and threads

- A Go panic becomes a failure of the fiber that made the call.
- Fibers that call Go run at the same time.
- **A Go object stays in the fiber that has it.** The compiler refuses to share it, unless `[go] concurrent` in `dovy.toml` names its type as safe for concurrent use.
