# 12. Modules, packages and projects

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 12.1 Files and packages

- A **package** is a directory. All `.dovy` files in it form one unit: they see each other's declarations without imports, in any order.
- A **sub-package** is a sub-directory. It is a separate package.
- A **project** is a tree of packages under `src/`, described by `dovy.toml`.

```
shop/
├── dovy.toml
├── dovy.lock
├── src/
│   ├── main.dovy                 package: shop (the root)
│   ├── orders/
│   │   ├── order.dovy            package: orders
│   │   ├── pricing.dovy
│   │   └── pricing_test.dovy     tests for the package, compiled only by `dovy test`
│   └── storage/
│       └── postgres/
│           └── repo.dovy         package: storage.postgres
├── tests/                        integration tests, using only the public API
└── benches/
```

Declarations may appear in any order within a file and within a package. There are no header files and no forward declarations.

## 12.2 Imports

```kotlin dovy
import orders.Order                       // one name
import orders.{Order, Invoice, price}     // several
import storage.postgres as pg             // the package, under another name
import http.Server as HttpServer          // one name, renamed
import math.*                             // everything public; flagged by a lint outside tests
pub import orders.Order                   // import and re-export
```

- Imports go at the top of a file and apply to that file only.
- A project's own packages are named by their path under `src/`. A dependency is named as in `dovy.toml`. A dependency may not have the same name as a top-level directory of the project.
- An imported package name can qualify its members: `pg.connect(...)`.
- An unused import is a warning. The formatter sorts imports.
- The standard prelude is imported everywhere: primitives, `String`, `List`, `Map`, `Set`, `Result`, `Error`, `print`, `require`, `fail` and the core traits.

**Dependencies between packages may not form a cycle.** Files inside one package may refer to each other freely.

## 12.3 The manifest

```toml
[package]
name = "shop"
version = "0.3.0"
edition = "2027"
description = "Order service"
license = "MIT OR Apache-2.0"

[dependencies]
http = "1.4"                                   # from the registry, compatible with 1.4
postgres = { version = "0.9", features = ["tls"] }
utils = { path = "../utils" }                  # a local package
metrics = { git = "https://example.com/metrics.git", tag = "v2.1.0" }

[python-dependencies]
numpy = ">=2.0"
torch = ">=2.5"

[c-dependencies]
sqlite3 = { header = "sqlite3.h", link = "sqlite3" }

[dev-dependencies]
testcontainers = "0.5"

[features]
default = ["json"]
json = []
tracing = ["metrics/tracing"]

[profile.release]
lto = true
debug = false
```

## 12.4 Versions and resolution

- Versions follow semantic versioning. `"1.4"` means at least 1.4.0 and below 2.0.0.
- `dovy.lock` records the exact version and checksum of every dependency. It is committed for applications.
- The resolver picks one version of each package per major version. Two incompatible major versions of one package may coexist in a build.
- `dovy add`, `dovy update` and `dovy remove` edit the manifest and the lock file.
- A registry serves published packages. Until it exists, `git` and `path` dependencies are the only sources.

## 12.5 Kinds of output

| Kind | Declared by | Output |
|---|---|---|
| Application | `src/main.dovy` with `fun main` | One static executable |
| Library | `src/lib.dovy` | A package others depend on |
| C library | `[lib] type = "c"` | A `.a` or `.so` with a generated C header |
| Python module | `[lib] type = "python"` | An importable extension module |
| Dovy dynamic library | `[lib] type = "dynamic"` | A `.so`, `.dylib` or `.dll` loaded by Dovy programs built with the same compiler; [chapter 23](23-targets-and-execution.md#239-libraries-dynamic-linking-and-plugins) |
| Plugin | `[lib] type = "plugin"` | A dynamic library implementing a plugin interface, loadable across compiler versions; [chapter 23](23-targets-and-execution.md#plugins) |

A project may have several executables under `src/bin/`.

A dependency is linked statically unless its entry says otherwise:

```toml
[dependencies]
reports = { version = "2.1", link = "dynamic" }                  # loaded at startup
pdf     = { version = "1.0", link = "dynamic", load = "lazy" }   # loaded on first use
```

## 12.6 Workspaces

```toml
[workspace]
members = ["api", "worker", "shared"]
```

A workspace builds several projects together with one lock file and one build cache.

## 12.7 Features and conditional compilation

```kotlin dovy
@When(feature = "tracing")
import metrics.trace

@When(os = "linux")
fun pollEvents(): List<Event> = epollWait()

@When(os = "macos")
fun pollEvents(): List<Event> = kqueueWait()
```

`@When` includes a declaration only if its condition holds. Conditions test `os`, `arch`, `feature`, `profile` (`dev` or `release`) and `test`. They combine with `all(...)`, `any(...)` and `not(...)`. Code excluded by `@When` is still parsed, so it cannot rot unnoticed.

## 12.8 Editions

`edition` in the manifest selects the version of the language syntax a package is written in. A new edition may change syntax or tighten rules. Packages of different editions link together freely, and `dovy fix --edition` rewrites a package for the next edition. This is how the language can correct mistakes without breaking existing code.

## 12.9 Build profiles

| | `dev` | `release` |
|---|---|---|
| Command | `dovy build`, `dovy run`, `dovy test` | `--release` |
| Backend | Cranelift | LLVM |
| Optimization | None | Full, with whole-program optimization |
| Debug info | Full | Off by default; `debug = true` keeps it |
| Overflow, bounds, `assert` | Checked | Checked |
| `debugAssert` | Checked | Removed |

Both profiles must produce the same observable behaviour. The test suite runs in both.

## 12.10 Cross-compilation

`dovy build --target linux-arm64` builds for another platform from any host, including WebAssembly with `--target wasm32-wasi` and `--target wasm32-web`. The list of targets and what each supports is in [chapter 23](23-targets-and-execution.md).
