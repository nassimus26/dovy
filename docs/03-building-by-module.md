# Building by module

Dovy is one repository with several products in it: the language (the `dovy` tool and its standard library), and projects written in Dovy on top of it, such as the database (Dovy-DB), the user interface toolkit (Dovy-UI) and the AI framework (Dovy-AI). Each product is a **module** that you build only when you need it. Building the language never builds the database or the UI, and a program that uses the database never pulls in the UI.

This holds at two levels: when you build this repository, and when your own project uses one of the modules.

## 1. The modules of this repository

| Module | Directory | What it is | Built by |
|---|---|---|---|
| `core` | `src/compiler-rs/`, `src/std/` | The `dovy` tool: compiler, runtime, package manager, language server, and the standard library compiled into it | Cargo |
| `db-drivers` | `src/packages/drivers/` | The drivers of other vendors' databases: `src/packages/drivers/postgres` (PostgreSQL), `src/packages/drivers/mysql` (MySQL and MariaDB), `src/packages/drivers/mongo` (MongoDB, with its document repositories in `mongo.docs`), `src/packages/drivers/sqlite` (SQLite, through the system's library). The standard library keeps the vendor-neutral APIs they implement: `sql` and `data` | `dovy` |
| `db` | `products/db/` | Dovy-DB ([design](first-projects/01-sharded-database.md), [docs](../products/db/docs/README.md)): `products/db/core` (storage engine, transactions, locks, catalog), `products/db/sql` (the relational model), `products/db/server` (the PostgreSQL server, with TLS and passwords), `products/db/documents` (the document model), `products/db/vectors` (vector search), `products/db/search` (full-text search), `products/db/hybrid` (text and vectors in one ranking), `products/db/geo` (geospatial data), `products/db/graph` (graphs), `products/db/timeseries` (time series), `products/db/keyspaces` (key-value with indexes), `products/db/migrate` (schema versioning), `products/db/s3` (backups in S3 and compatible object stores) | `dovy` |
| `stream` | `products/broker/` | Dovy-Broker ([docs](../products/broker/docs/README.md)), Phase 5: `products/broker/broker` (the broker: Kafka's wire protocol over partitions stored in Dovy-DB), `products/broker/server` (the `dovy-broker` command) | `dovy` |
| `ui` | `products/ui/` | Dovy-UI ([chapter 30](../spec/30-user-interfaces.md)), Phase 5 | `dovy` |
| `ai` | `ai/` | Dovy-AI, Phase 5 | `dovy` |
| `3d` | `products/3d/` | Dovy-3D ([docs](../products/3d/docs/README.md)): `3d` (the `dovy3d` package: meshes, transforms, PLY, OBJ, glTF and STL, a CPU rasterizer), `products/3d/ui` (`dovy3dui`, the `Viewport3D` widget), `products/3d/examples/viewer` (a model viewer) | `dovy` |
| `hosting` | `hosting/` | Shared hosting ([chapter 31.11](../spec/31-scripting.md)): `hosting/serve`, the `dovy-serve` program behind `dovy serve`, which serves a folder of `.dovy` pages over HTTP, FastCGI or CGI | `dovy` |
| `kafka` | `src/packages/kafka*` | The Kafka client | `dovy` |
| `keystores` | `src/packages/keystore-*` | Key stores (Java key stores) | `dovy` |
| `ml-native` | `src/packages/xgboost`, `src/packages/lightgbm`, `src/packages/onnxruntime` | XGBoost, LightGBM and ONNX Runtime through their C APIs, and `ml` layers exported to ONNX: models run with no Python | `dovy` |

`core` is the only module everything needs. The others are ordinary Dovy packages, grouped in the repository's [`dovy.toml`](../dovy.toml) as a [workspace](../spec/12-modules-and-packages.md) with one group per module. The `dovy` tool contains none of them: it carries the standard library's sources and the runtime, nothing else. A directory that does not exist yet, such as `products/ui/` before Phase 5, is a module with no packages, and building it does nothing.

**The rule between modules.** `core` depends on no other module. Every other module depends on `core` and on the modules it declares, through `path` dependencies in its packages' `dovy.toml`, never by reaching into another module's files. A test fails when a package depends on a module it has not declared, so no module grows a hidden dependency that would make you build more than you asked for.

| Module | May depend on |
|---|---|
| `db-drivers` | `core` |
| `db` | `db-drivers`, and the Kafka client of `packages` (only `products/db/replicate-stream`, so only programs that use it link librdkafka) and its `dovyflow` package (`products/db/flow`); its tests also use `stream` |
| `ai` | `db` |
| `packages` | `core`; the tests of Dovy-Flow's web pages and editor also use the SQLite driver of `db-drivers` |
| `cache` | The `dovyflow` package of `packages` (only `products/cache/flow`) |
| `hosting` | `db-drivers` (the MySQL driver, for sites' databases) |
| `3d` | `ui` (only `products/3d/ui` and its examples: the `dovy3d` package depends on `core` alone) |

Building or testing the `db` group needs librdkafka (`sudo apt install librdkafka-dev`, `brew install librdkafka`). The `ml-native` group needs the three libraries it binds (`brew install xgboost lightgbm onnxruntime`; on Linux, the distribution's packages or the shared libraries of the official releases in `/usr/local/lib`).

## 2. Building

`build.sh` builds `core` with Cargo, then the modules named, with the `dovy` it just built:

```bash
./build.sh                  # core only: the dovy tool, at target/release/dovy
./build.sh db               # core, then the database
./build.sh db ui            # core, the database and the UI
./build.sh all              # core and every module
./build.sh --test db        # core, then the database's tests
./build.sh --list           # the modules and their directories
```

`core` itself is always `cargo build --release -p dovy_cli` (or `cargo build` for a debug build), which builds nothing outside `src/compiler-rs/` and `src/std/`. Once the tool is built, `dovy` builds modules directly:

```bash
dovy build --group db       # every package of the database
dovy test --group db,ui     # the tests of two modules
dovy check --group ai       # the errors of a module, with nothing built
dovy build --group all -j 2 # two packages at a time (the default is one for each processor)
dovy build -p dovydb_sql    # one package, and the packages it depends on
```

A package outside the group that a member depends on is built as that member's dependency, never as a target of its own: `dovy build -p dovydb_sql` builds `products/db/core` because the SQL package needs it, and nothing else.

`dovy test --group db` builds the tests of the group's packages at once, then runs them one package after the other, in order: two packages' tests never run together, so they may use the same port or file.

**Tests.** `cargo test --workspace` tests `core` and, through `src/compiler-rs/dovy_cli/tests/build.rs`, every module, which is what continuous integration runs. To test `core` without a module, name the modules you want in `DOVY_MODULES`:

```bash
DOVY_MODULES=core cargo test --workspace      # the language only
DOVY_MODULES=core,db cargo test --workspace   # the language and the database
```

Without `DOVY_MODULES`, every module is tested.

## 3. Using a module in your own project

A module is a set of packages, so a project uses one by depending on the packages it needs, like any other dependency ([chapter 12.4](../spec/12-modules-and-packages.md)). Nothing is installed beside the `dovy` tool, and a project that does not depend on a module never downloads or compiles it.

```toml
[dependencies]
# Dovy-DB embedded in the program: the engine and the relational model.
dovydb     = { git = "github.com/nassimus26/dovy", dir = "products/db/core", version = "0.1" }
dovydb_sql = { git = "github.com/nassimus26/dovy", dir = "products/db/sql", version = "0.1" }
```

A program that talks to another vendor's database depends on its driver the same way, and keeps writing against `sql`:

```toml
[dependencies]
postgres = { git = "github.com/nassimus26/dovy", dir = "src/packages/drivers/postgres", version = "0.1" }
```

Versions of a package in a subdirectory are tags such as `products/db/core/v0.1.0`; until the first ones are published, depend on a commit or on a local checkout (`{ path = "../dovy/products/db/core" }`).

Three things keep a program from paying for what it does not use, inside a module as well as between modules:

- **Packages.** A module is split into packages along what people choose separately: Dovy-DB has its engine (`products/db/core`) apart from each data model (`products/db/sql`, `products/db/documents`, `products/db/vectors`, `products/db/search`, `products/db/geo`, `products/db/graph` and `products/db/timeseries`), from its server (`products/db/server`) and from its object-store backups (`products/db/s3`), so an embedded key-value store depends on `products/db/core` alone, a document store on `products/db/core` and `products/db/documents`, and only a program that serves PostgreSQL clients links the server and its TLS. Dovy-UI keeps its renderer backends apart in the same way.
- **The standard library.** A program compiles only the standard library packages it imports, and those they import. Importing `time` does not compile `http`.
- **Linking.** Only the code a program can reach is linked. `dovy build --size-report` shows what each package added to the executable.

Where one package has optional parts that do not deserve packages of their own, it declares them as `[features]` ([chapter 12.7](../spec/12-modules-and-packages.md#127-features-and-conditional-compilation)) and the program enables the ones it wants, such as the Dovy-DB server's data models (`--features sql,documents`) or Dovy-UI's targets.

## Modules that keep their distance

As a program grows, say which of its own packages may import which, in `dovy.toml`:

```toml
[modules]
orders = ["catalog"]
billing = ["orders"]
catalog = []
```

`billing` may now import `orders`, and the compiler refuses an import the other way:

```text
error: the module `orders` may not import `billing`
 --> src/orders/orders.dovy:1:17
help: if it should, say so in [modules] of dovy.toml: `orders = ["catalog", "billing"]`
```

A module sees the package of another, not the packages inside it: `billing` imports `orders`, never `orders.storage`. The root package, which puts the modules together, and tests import anything. When `billing` must act on something `orders` did, let it handle an [event](11-application-services.md#events) instead of being called.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
