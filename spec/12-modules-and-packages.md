# 12. Modules, packages and projects

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 12.1 Files and packages

- A **package** is a directory. All `.dovy` files in it form one unit: they see each other's `internal` and `pub` declarations without imports, in any order. A declaration with no modifier stays private to its file ([chapter 6](06-visibility.md)).
- A **sub-package** is a sub-directory. It is a separate package. Its name is the directory's, which is a lowercase identifier not starting with `__` (`orders`, `order_items`), so that `orders.Order` never reads as a type's member. A directory under `src/` that holds no `.dovy` file at any depth is data, not a package, and may be named anything (`src/EN/strings.txt`); one named otherwise that holds Dovy source is a build error.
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
├── tests/                        integration tests; `@PublicApiOnly` limits a file to the public API (19.2)
└── benches/
```

Declarations may appear in any order within a file and within a package. There are no header files and no forward declarations.

## 12.2 Imports

```kotlin dovy
import orders.Order                       // one name
import orders.{Order, Invoice, price}     // several
import storage.postgres as pg             // the package, under another name
import http.Server as HttpServer          // one name, renamed
import math.*                             // everything public
pub import orders.Order                   // import and re-export
```

- Imports go at the top of a file and apply to that file only.
- A project's own packages are named by their path under `src/`; its root package, by the project's name (`[package] name`), so a sub-package can import it: `import mongo` in `mongo/src/docs/`. A dependency is named as in `dovy.toml`. A dependency may not have the same name as a top-level directory of the project.
- An imported package name can qualify its members: `pg.connect(...)`.
- An unused import is a warning. The formatter sorts imports.
- The standard prelude is imported everywhere: primitives, `String`, `List`, `Map`, `Set`, `Result`, `Error`, `print`, `require`, `fail` and the core traits. A name imported explicitly hides the prelude's name in that file, annotations included: after `import myorm.Repository`, `@Repository` is `myorm`'s. A package's own declaration hides the prelude's name in that package the same way, so a name the prelude gains later never breaks a program that already declares it (only the built-in names, the primitives, `print`, `require` and `fail`, cannot be declared).

**Packages of one project may import each other in a cycle.** Files inside one package refer to each other freely, and so do the packages of one project: `orders` may import `billing` while `billing` imports `orders`. Splitting a project into packages is a matter of organization, never a fight with the compiler.

- **How it compiles.** The compiler finds each strongly connected group of packages, the packages that import each other directly or through others, and checks each group as one unit, after the groups it imports. The incremental query graph ([21.3](21-implementation.md)) tracks each function body on its own, so a cycle costs nothing when one file changes: only the bodies that read what changed are checked again.
- **Libraries may not form a cycle.** Between the projects of a dependency graph (12.4), cycles stay forbidden: `a` depending on `b` while `b` depends on `a` is an error that shows the chain, `a → b → a`. Versions, the lock file and `dovy release` need an order in which each library comes after what it depends on. Two libraries that need each other belong in one project, or share a third library.
- **Initialization cycles are compile errors.** A top-level value (`const`, `lazy let`) whose initializer needs that same value, directly, through other top-level values, or through the functions their initializers call, is reported with its chain: `` `limit` needs its own value to be computed: `limit` reads `cap`, which reads `limit` ``. The check follows every call the compiler can see statically, across packages; a call through a trait object or a function value is not followed, and such a cycle fails at run time with the chain of values being initialized instead of overflowing the stack.

## 12.3 The manifest

```toml
[package]
name = "shop"
version = "0.3.0"
edition = "2027"
dovy = "0.1"                                                   # the toolchain versions it builds with
description = "Order service"
license = "MIT OR Apache-2.0"

[dependencies]
http = "github.com/dovy-lang/http@1.4"                        # newest tag compatible with 1.4
postgres = { git = "github.com/dovy-lang/postgres", version = "0.9", features = ["tls"] }
utils = { path = "../utils" }                                  # a local package
metrics = { git = "https://gitlab.example.com/ops/metrics", tag = "v2.1.0" }

[c-dependencies]                                               # C and C++ libraries; 12.11
sqlite3 = { vcpkg = "sqlite3", version = "3.46", header = "sqlite3.h" }

[python-dependencies]                                          # PyPI; 12.11
numpy = ">=2.0"
torch = ">=2.5"

[rust-dependencies]                                            # crates.io; 12.11
serde_json = "1.0"

[java-dependencies]                                            # Maven Central; 12.11
pdfbox = "org.apache.pdfbox:pdfbox:3.0.3"

[dev-dependencies]
testcontainers = "github.com/dovy-lang/testcontainers@0.5"

[features]
default = ["json"]
json = []
tracing = ["metrics/tracing"]

[profile.release]
lto = true
debug = false

[lints]
unproved-condition = "warn"                                    # or "allow", "deny"; 32.8

[tasks]                                                        # `dovy task dev`; 18.1
dev = "run --watch"
seed = ["run", "tools/seed.dovy", "--", "the first shop"]
```

`dovy` names the versions of the toolchain the project builds with, as a requirement written like a dependency's (`"0.1"`, `">=0.1.1, <0.3"`). A `dovy` outside it stops with the version the project asks for, and the editor plugins download a release that satisfies it ([18.5](18-tooling.md#185-editor-support)). Without it, any version builds the project.

### Modules

A large program is easier to change when its parts know little of each other. `[modules]` names the parts, each a package of the project with its sub-packages, and the packages of the project each may import. The compiler holds the program to it:

```toml
[modules]
orders = ["catalog", "billing.api"]
billing = []
catalog = []
```

- A module imports the packages it lists, its own, the standard library and the project's dependencies. Any other import is an error that names the line to change in `dovy.toml` if it should be allowed.
- Of another module, only the module's own package is visible, such as `orders`; `orders.storage` is inside it. `orders` can make an inner name visible with `pub import`, and a list can name an inner package on purpose (`billing.api`).
- A package in no module is not limited, but does not see inside the modules either.
- The root package puts the modules together and imports what it likes; so do tests.
- A module inside another (`"orders.pricing"`) has rules of its own; a package belongs to the innermost module that holds it.
- A name that is no package of the project is an error.

Modules speak to each other without importing each other through events (24.9): `billing` handles `OrderPlaced` with `@On`, from a package both may import.

Status: implemented in both compilers.

## 12.4 Dependencies, versions and resolution

Dovy dependencies come from Git repositories, addressed by URL, with GitHub as the primary host. Libraries in other languages come from their own ecosystems ([12.11](#1211-foreign-dependencies)). A registry adds discovery, search and a shorter form on top of the same repositories, with no server: its index is a Git repository too (see *The registry*).

### Declaring a dependency

```toml
[dependencies]
# Short form: repository and version requirement
http     = "github.com/dovy-lang/http@1.4"

# From the registry: a bare version
json     = "1.2"

# Long form, for everything else
orm      = { git = "github.com/acme/orm", version = "=0.9.3" }                 # exact version
metrics  = { git = "github.com/acme/metrics", tag = "v2.1.0" }                 # a tag, version or not
tools    = { git = "github.com/acme/tools", branch = "main" }                  # follows a branch
parser   = { git = "github.com/me/parser", rev = "4f1c2e9b" }                  # one commit
core     = { git = "github.com/acme/platform", dir = "packages/core", version = "2" }   # a package in a subdirectory
internal = { git = "git@github.com:acme/internal.git", version = "1.2" }       # private, over SSH
utils    = { path = "../utils" }
```

- **The key is the import name.** `import http` in the code; `dovy add` uses the repository name unless told otherwise.
- **Exactly one of** `version`, `tag`, `branch` or `rev` selects what to build. With none, the newest version tag is used and written into the manifest.
- **Repository URLs.** `github.com/owner/repo` is short for `https://github.com/owner/repo`. Any Git host works with a full `https://` or SSH URL: GitLab, Bitbucket, GitHub Enterprise and self-hosted servers. Plain `http://` and `git://` are refused.
- **A repository may hold several packages.** `dir` names the directory of the package's `dovy.toml`. The default is the repository root.
- `features`, `default-features = false`, `optional = true`, `link` and `load` ([12.5](#125-kinds-of-output)) apply to every form. `features` lists the features of the dependency this project asks for, `default-features = false` leaves out its `default` list, and `optional = true` makes the dependency part of a build only when a feature enables it ([12.7](#127-features-and-conditional-compilation)).

### Versions are Git tags

- A tag of the form `v1.4.2` or `1.4.2` is version 1.4.2 of the package at the repository root. For a package in a subdirectory, the tag is `<dir>/v1.4.2`, such as `packages/core/v2.0.1`. Other tags are not versions.
- The `version` in the tagged commit's `dovy.toml` must equal the tag. A tag that disagrees is ignored, with a warning that names it.
- Pre-releases such as `v2.0.0-beta.1` are chosen only when a requirement names a pre-release.

| Requirement | Means |
|---|---|
| `"1.4"` or `"^1.4"` | At least 1.4.0 and below 2.0.0 |
| `"0.9"` | At least 0.9.0 and below 0.10.0: before 1.0, the minor version is the breaking one |
| `"~1.4.2"` | At least 1.4.2 and below 1.5.0 |
| `"=1.4.2"` | Exactly 1.4.2 |
| `">=1.2, <1.6"` | A range |

### Resolution

- **Identity.** A package is identified by its normalized repository URL and `dir`. `github.com/Acme/ORM.git` and `https://github.com/acme/orm` are the same package; a fork is a different package unless `[patch]` says otherwise.
- **Choice.** The resolver collects the requirements on each package from the whole graph and picks the newest version tag that satisfies all of them. It allows one version of a package per major version in a build (two major versions may coexist, as different packages).
- **Algorithm.** Version solving is complete: if a solution exists, it is found. When none exists, the error explains the conflict as a chain: "`api` needs `orm ^1.2`, `billing` needs `orm ^2.0`, and `orm` 1.x and 2.x cannot both satisfy `report`".
- **Branches and commits.** A `branch` dependency resolves to the branch's current commit when the lock file is created or updated, and stays there until `dovy update`. A library whose own dependencies use `branch` or `rev` gets a warning, because its users cannot share a version with it.
- **Tag listing** uses the Git protocol, not a host's web API, so it is not subject to API rate limits and works the same on every host.

### The lock file

`dovy.lock` pins the whole graph. It is generated, sorted and diff-friendly:

```toml
[[package]]
name     = "http"
source   = "git+https://github.com/dovy-lang/http"
version  = "1.4.3"
tag      = "v1.4.3"
commit   = "9c52799e1b2f4a7d0c3e5b8a6f1d2c4e7a9b0c1d"
checksum = "sha256:6f1e0c2a9d4b7e3f..."
```

- **`commit`** is the full commit hash, and **`checksum`** is a SHA-256 hash of the package's source files, normalized for line endings and independent of Git. Both are verified on every fetch.
- **A moved tag is an error.** If a version tag now points to a different commit than the lock file records, the build stops and names the tag, the old and the new commit. Updating past it takes an explicit `dovy update <name>`.
- The lock file is committed for applications and for libraries. A library's lock file is used for its own builds and tests, and ignored when it is a dependency.
- The lock file holds the `[dev-dependencies]` too, whichever command writes it: `dovy build` and `dovy run` compile without them and leave their entries in place, so that building and testing in turn never changes the file.
- Builds with the same sources, lock file, compiler, target and build options are reproducible ([chapter 23](23-targets-and-execution.md#234-cross-compilation)).

### Cache, offline builds and vendoring

- **Cache.** Fetched packages are stored once per machine under `~/.dovy/cache` (`DOVY_HOME` moves it), addressed by checksum and read-only, and shared by every project. Only the locked commit is fetched, never the full history. `dovy cache clean` empties it.
- **No Git needed.** `dovy` has a built-in Git client, so neither builds nor CI machines need Git installed.
- **Prefetch.** `dovy fetch` downloads everything in the lock file and does nothing else, for container image layers and CI caches.
- **Offline.** `dovy build --offline` uses only the cache and `vendor/`, and fails with the list of what is missing rather than reaching the network.
- **Vendoring.** `dovy vendor` copies every dependency's source into `vendor/`, with the lock file's checksums. When `vendor/` exists and matches the lock file, builds use it and never touch the network. It can be committed, for air-gapped builds and audits.
- **Mirrors.** `~/.dovy/config.toml` can redirect hosts for an organization: `[mirrors] "github.com" = "https://git.internal.example/github"`. The lock file keeps the original URLs, so it stays portable.

### Private repositories

- Fetching over HTTPS uses the system's Git credential helper, the same login `git` uses on that machine, including GitHub's and the operating system's credential stores.
- SSH URLs use the SSH agent and `~/.ssh/config`.
- In CI, `DOVY_GIT_TOKEN`, or a token per host in `~/.dovy/config.toml`, authenticates without a credential helper. Tokens are never written to the lock file, logs or build output.

### Overriding a dependency

```toml
[patch]
"github.com/acme/orm" = { path = "../orm" }                          # work on a local checkout
"github.com/dovy-lang/http" = { git = "github.com/me/http", branch = "fix-timeout" }
```

`[patch]` replaces a package everywhere in the graph, including inside other dependencies, while keeping its identity. It applies to the project being built and is ignored when that project is itself a dependency.

### Commands

| Command | Effect |
|---|---|
| `dovy add github.com/acme/orm@0.9` | Add a dependency, resolve and update the lock file. `--branch`, `--rev`, `--tag`, `--dir`, `--dev`, `--features` and `--optional` select the other forms |
| `dovy add json`, `dovy add json@1.2` | Add a package of the registry; without a requirement, the newest published version's line. `--registry` names another registry |
| `dovy add --c sqlite3`, `--python pandas`, `--rust serde_json`, `--java g:a:v`, `--js chart.js` | Add a foreign library in one step, also written `py:pandas`, `rust:serde_json`: the entry, the interpreter or toolchain it needs, the lock, the build or install, and its typed bindings (12.11). A library with a native Dovy replacement adds that instead ([15.10](15-interop.md#1510-native-dovy-libraries-first)). `dovy remove --python pandas` and the others undo it. For C: an installed library (`--c libpng@1.6`), `--c sqlite3 --vcpkg`, Conan's `--c zstd/1.5.6`, or `--c --git URL`, with `--header` when the header is not named as the library |
| `dovy search json parser` | Search the registry by name, keyword and description |
| `dovy remove orm` | Remove it |
| `dovy update`, `dovy update orm` | Move to the newest versions the requirements allow, and follow branches |
| `dovy outdated` | Show newer versions, including those outside the requirements |
| `dovy tree`, `dovy why orm` | Show the graph, and why a package is in it |
| `dovy fetch`, `dovy vendor` | Prefetch, or copy into `vendor/` |
| `dovy release 1.5.0` | Check the public API against the previous version tag, refuse a breaking change without a major bump, set the version in `dovy.toml`, commit it and create the tag `v1.5.0` (or `<dir>/v1.5.0`); `--push` pushes both. A version that is not newer than the last tag is refused. `dovy check --compatibility 1.4.0` shows the comparison without releasing. A declaration removed or whose signature changed is breaking, one added is not, except a trait's function with no body; what counts for annotations, and for a function that newly parks or takes a lock, is in [33.5](33-costs-states-compatibility.md#335-compatibility-checked-by-the-compiler). `--compatible NAME` answers for what the comparison could not decide |
| `dovy publish` | Make the registry entry of the version in `dovy.toml` from its pushed tag, and propose it to the registry (see *The registry*) |

### Safety

- Fetching and resolving never run code from a dependency.
- Compile-time code cannot reach the network or files outside the project ([chapter 13](13-annotations-and-comptime.md)).
- `dovy audit` checks the locked versions against an advisory database kept in a public Git repository, and reports `unsafe` and foreign code in the graph ([chapter 18](18-tooling.md#1811-supply-chain-safety)).

### The registry

The registry adds discovery, search and a shorter form, and changes nothing above. It needs no server: its index is a public Git repository, read with the built-in Git client, added to by pull request, and searched on a static site built from it.

- **A bare version**, `json = "1.2"`, means "the package `json` of the default registry". The long form names another registry or another package name: `serde = { registry = "acme", package = "json", version = "2" }`.
- **The index.** The default registry's index is `github.com/nassimus26/dovy-index` (`DOVY_REGISTRY` replaces it). It holds one file per published version, `packages/<ab>/<name>/<version>.toml`, where `<ab>` is the name's first two characters, recording the repository, `dir`, tag, full commit hash and checksum, with the description, keywords and license. Resolution reads the package's files from the index's newest commit, fetched without history and cached like any repository, then resolves against the repository as above. Only published versions are chosen; a version whose tag has moved away from the recorded commit is skipped with a warning, and a checksum that differs from the recorded one stops the build.
- **Identity.** A package from the registry is the repository the index names, so its lock file entry is the same as the Git form's, existing manifests and lock files stay valid, and a project can switch between the two forms without a rebuild. A name belongs to the repository that first published it.
- **Offline.** The index is cached; `--offline` uses the cached index, and without one, the lock file's repository.
- **Publishing.** `dovy release 1.5.0 --push` sets the version, commits, tags and pushes. `dovy publish` then fetches that tag as anyone would, checks its `dovy.toml`, computes the checksum, makes sure the name is free or already the package's and the version new, and prints the entry with a link to GitHub's page that proposes it as a new file of the index: GitHub makes the fork and the pull request. `--index <clone>` writes it into a local clone of the index instead.
- **Checks.** The index's continuous integration checks every pull request without trusting it: the entry is well formed and at its path, merged entries are never changed except to set `yanked = true` and never removed, a package's versions keep one repository, a new name is not one character of `_` away from another, and the tag, the commit, the tagged `dovy.toml` and the checksum match the repository. The checks need only Python and Git.
- **Yanking.** Setting `yanked = true` in a version's file keeps it out of new resolutions; lock files that already hold it keep building.
- **Search.** `dovy search` reads the index. Each merge also publishes a search page and `packages.json` with GitHub Pages.
- **More registries.** `[registries]` in `~/.dovy/config.toml` or in the manifest names other indexes, private ones included: `acme = "github.com/acme/dovy-index"`. A registry named in a dependency's own manifest is found from that manifest.
- **A package disappears with its repository.** The index keeps its commit and checksum, so a mirror or a vendored copy can still be checked, but the registry does not store sources.

The template of an index repository, with its checks and its search page, is in `registry/index-template` of the Dovy repository.

## 12.5 Kinds of output

| Kind | Declared by | Output |
|---|---|---|
| Application | `src/main.dovy` with `fun main` | One static executable |
| Library | `src/lib.dovy` | A package others depend on |
| C library | `[lib] type = "c"` and `src/lib.dovy` | A `.a` and a `.so` or `.dylib` exporting the `@Export` functions, with a generated C header (15.2) |
| Python module | `[lib] type = "python"` | An importable extension module |
| Java library | `[lib] type = "java"` | A jar with generated Java classes over the Foreign Function and Memory API (JNI below Java 22) and the native library of each target, with its `pom.xml` (15.5) |
| Dovy dynamic library | `[lib] type = "dynamic"` | A `.so`, `.dylib` or `.dll` loaded by Dovy programs built with the same compiler; [chapter 23](23-targets-and-execution.md#239-libraries-dynamic-linking-and-plugins) |
| Plugin | `[lib] type = "plugin"` | A dynamic library implementing a plugin interface, loadable across compiler versions; [chapter 23](23-targets-and-execution.md#plugins) |

A project may have several executables under `src/bin/`.

A dependency is linked statically unless its entry says otherwise:

```toml
[dependencies]
reports = { git = "github.com/acme/reports", version = "2.1", link = "dynamic" }              # loaded at startup
pdf     = { git = "github.com/acme/pdf", version = "1.0", link = "dynamic", load = "lazy" }   # loaded on first use
```

## 12.6 Workspaces

```toml
[workspace]
members = ["api", "worker", "shared"]
```

A workspace builds several projects together with one lock file and one build cache.

**One lock file.** `dovy.lock` is at the workspace's root, beside the `dovy.toml` that declares the members, and pins what all of them depend on; a member has none of its own, and one found beside a member is not read. Whichever member a command is run for, and from whichever directory, the same file is read and kept:

- **The members agree.** A package that several members depend on is locked at one version, the newest that every member's requirements accept, so a library is the same code in every program of the workspace. When no version satisfies them all (one member wants `=1.0.0`, another `=1.1.0`), each keeps a version of its own and the file holds both.
- **It moves only when asked.** Adding a member, or a dependency to a member, keeps every version already locked and adds what is new. `dovy update` in a member moves what that member depends on, as far as the other members' requirements allow.
- **It holds nothing unused.** A package that no member depends on any more leaves the file the next time a member is built.
- **Local packages** are written by their path from the workspace's root (`path+db/core`), whichever member names them.
- **Foreign libraries** (12.11) are locked for the member that declares them: their `[[foreign]]` entries carry `member = "apps/api"`, the member's path from the root, since two members may pin different interpreters or different versions of a C library.
- **Moving to it.** The first build of a workspace whose members have lock files of their own starts from the versions those files pin, writes the workspace's file, and names the members' files, which can then be removed.
- A member built on a machine where the root is absent (its directory alone was copied) is a project of its own again, with a lock file of its own.

**One build cache.** Each member's outputs stay in its own `target/`; what the compiler keeps to build faster next time, the machine code of each function by its content, is kept once in `target/` at the workspace's root, so code that several members have in common, their shared packages and what they use of the standard library, is compiled once.

Groups name sets of members, so one repository can hold a core and packages built only when asked for:

```toml
[workspace]
members = ["packages/*", "db/*"]

[workspace.groups]
drivers = ["packages/sql-postgres", "packages/sql-mysql", "packages/sql-sqlite"]
kafka = ["packages/kafka"]
db = ["db/*"]
default = ["drivers"]
```

`dovy build --group drivers` builds, `dovy test --group kafka` tests and `dovy check --group db` checks the members of one group, `--group a,b` several, `--group all` every member, and `-p <member>` one member. A group lists members by path, and paths may end in `*`. Without `--group` or `-p`, a build covers `default` if it is declared, and every member otherwise. `dovy check` names each member (`Checking <member>`) before its problems, checks every one even after one fails, and fails if any did; `--watch` and `--json` follow one program, so in a workspace they take one member (`-p`).

Members are built and checked several at once, one for each processor unless `--jobs N` (`-j N`) says otherwise. Each member is still built as if alone, and what it prints is held until the members before it have ended, then shown as it comes, so the output and the result are the same whatever the number of jobs and whichever member finishes first. A failing member does not stop the others.

`dovy test` over several members builds their tests at once too, and runs them one member after the other, in the members' order: the tests of two members may want the same port, file or database, and `@Serial` ([19.1](19-testing.md)) orders only the tests of one program. So a member's tests start when the members before it are done, and each member's tests run several at once as they do alone (`--jobs N` is, here, the number of tests of a member at once; `--jobs 1` also builds the members one at a time). What the member in turn prints is shown as it comes, so its tests are followed as they run, and `--format teamcity` fills a test tree live. What the members share on the machine, the downloads and the C libraries built in `~/.dovy`, is changed by one of them at a time ([18.10](18-tooling.md#1810-build-cache)). A member a group needs that is outside the group is built as its dependency, not as a target. Dovy's own repository uses this to build by module: the language (`core`, built by Cargo) never builds the database, the UI or the AI framework, each of which is a group (`db`, `ui`, `ai`) that `build.sh` builds only when named, and a module depends only on `core` and the modules it declares ([Building by module](../docs/03-building-by-module.md)).

- Status:
  - Done:
    - `[workspace] members` and `[workspace.groups]`, with paths ending in `*` and groups that name other groups.
    - `dovy build`, `dovy test`, `dovy check` and `dovy run` take `--group a,b`, `--group all` and `-p <member>` (by directory, path or package name). In a workspace without a package of its own, a build covers `default`, or every member.
    - Members build and check in parallel (`--jobs N`, by default one for each processor), with the same output in the same order as one at a time; each says what it built when it is done.
    - Each member builds as if built alone, so a member outside the group is built as a dependency. A package without `src/main.dovy` is checked rather than linked.
    - This repository's `dovy.toml` declares one group per module (`drivers`, `kafka`, `keystores`, `db`, `ui`, `ai`), and `build.sh` builds the compiler (`core`) and then the modules named, tests them with `--test`, and lists them with `--list`. `DOVY_MODULES` limits which modules `cargo test` covers, and a test checks that each module's packages depend only on `core` and the modules it declares.
    - One build cache at the workspace's root, shared by the members and safe for members built at once (entries are named by their content and put in place by renaming). Two programs of this repository's database have 4,024 of their 13,769 compiled functions in common.
    - One lock file at the workspace's root for all members: one version of a shared package wherever the requirements allow, unused entries removed, foreign entries by member, members' older lock files taken as the starting point. This repository's 16 member lock files became one.
    - `dovy test` over several members builds their tests at once and runs them one member after the other, in the members' order, with the output of one member at a time.

## 12.7 Features and conditional compilation

```kotlin dovy
@When(feature = "tracing")
import metrics.trace

@When(os = "linux")
fun pollEvents(): List<Event> = epollWait()

@When(os = "macos")
fun pollEvents(): List<Event> = kqueueWait()
```

`@When` includes a declaration, an import or a member of a type only if its condition holds. A condition is one or more arguments, all of which must hold. A named argument tests one fact: `os = "linux"` (`linux`, `macos`, `ios`, `android`, `windows`, `wasi`, `web`), `arch = "arm64"` (`x64`, `arm64`, `wasm32`), `profile = "release"` (`dev`, or `release` with `--release`) and `feature = "tracing"`. Any other condition is an expression over `os`, `arch`, `profile`, `test` (tests are being compiled, as by `dovy test`) and `feature("name")`, combined with `==`, `!=`, `and`, `or`, `not` and parentheses:

```kotlin dovy
@When(os == "linux" or os == "macos")
fun pollEvents(): List<Event> = unixPoll()

@When(test)
fun resetForTests() { ... }

@When(not feature("tracing"))
fun trace(event: String) {}
```

A name or a value `@When` does not know, such as `os = "linx"`, is a compile error rather than code that is silently never compiled. So is a feature the package does not declare, here and in `Feature.enabled`: "`tracng` is not a feature of this package: its only one is `tracing`". A single file has no `[features]`, so any name may be asked there. Code excluded by `@When` is still parsed, and its syntax errors are reported, so it cannot rot unnoticed; it is not type-checked, since it may call what exists only on its own target. Excluded code is left out before anything else reads the file, so two declarations of one name for different targets do not clash. An import that is left out brings nothing into the build: when its condition cannot hold for the target and the features being built, the package it names is not compiled or linked, and the header, schema or Python module of a foreign import ([15](15-interop.md)) is not read, so `@When(os = "windows") import c "windows.h"` costs nothing elsewhere. (What depends only on `test` or `profile` is prepared in every case, and left out of the code as the build decides.)

A feature is enabled by `--features a,b` on the command line or by the `default` list of `[features]`, which `--no-default-features` leaves out; each feature enables the features it lists, and `dep/feature` names a feature of a dependency. Naming a feature that `[features]` does not declare is an error listing the declared ones.

### Features of dependencies

A package's features are its own. `[features]` of its manifest says which exist, and its code reads only those: `feature = "tls"` in the package `postgres` asks whether `postgres` was built with its `tls`, whatever the program's features are called. The command line and the `default` list choose the features of the project being built. Its dependencies get theirs from the packages that depend on them:

```toml
[dependencies]
postgres = { version = "0.9", features = ["tls"] }                 # its defaults, and `tls`
json     = { version = "1.4", default-features = false }           # none but those asked for
metrics  = "1.2"

[features]
default = ["json-fast"]
json-fast = ["json/simd"]         # enabling `json-fast` here enables `simd` of `json`
tracing   = ["metrics/tracing"]
```

- `features = [...]` in the entry of a dependency enables those features of it, always.
- `key/feature` in a feature of this package enables that feature of the dependency imported as `key`, when the feature of this package is enabled.
- The dependency's `default` list is enabled too, unless the entry says `default-features = false`.

A package is compiled once for a build, however many packages depend on it, so it gets the union of what its dependents ask for: a feature is on when any of them asks for it, and the `default` list is left out only when all of them say `default-features = false`. Features therefore only add: a feature must never remove or change what the package offers without it, since another dependent may count on that. The members of a workspace are each built with their own choice, like projects apart ([12.6](#126-workspaces)), and `--features` names features of each member it builds.

`dovy` checks the names when it reads the manifests: what a feature lists must be a feature of the same package or `key/feature` of one of its dependencies, and asking a dependency for a feature it does not declare is an error that names the package and lists its features. A feature's name is letters, digits, `_` and `-`, starting with a letter. Changing the features of a build rebuilds what reads them and nothing else.

### Optional dependencies

```toml
[dependencies]
postgres = { version = "0.9", optional = true }
redis    = { version = "2.0", optional = true }

[features]
default = ["postgres"]
cache   = ["redis/cluster"]       # enables `redis`, with its `cluster`
```

A dependency marked `optional = true` is part of a build only when asked for, so a package can offer what needs a large library without making every program that uses it pay for that library. It is a feature of the package that declares it, named by its key: here `postgres` and `redis` are features beside `cache`, enabled like any other, by `--features redis`, by a feature that lists `redis` or `redis/cluster`, by the `default` list, or by a dependent's `features = ["redis"]`. `[features]` may declare a feature of the same name, to say what else it enables.

The code that uses an optional dependency is compiled only with it, under the same name:

```kotlin dovy
@When(feature = "redis")
import redis.Client

@When(feature = "redis")
pub fun cached(key: String): String? = Client.shared().get(key)

@When(not feature("redis"))
pub fun cached(key: String): String? = null
```

When no feature enables it, the dependency and what only it brings are left out: not compiled, not linked and not listed in the build's bill of materials, and the C libraries it declares ([12.11](#1211-foreign-dependencies)) are neither fetched nor built ([18.12](18-tooling.md#1812-bill-of-materials-and-provenance)). An import of it outside `@When` is then an error that names the feature to enable. The lock file is the same for every choice of features: it pins optional dependencies like the others, so enabling one later builds the version already locked, and `dovy tree` shows them all: an optional dependency is marked `(optional)`, or `(optional, left out)` when the features asked do not enable it, and `dovy tree --json` gives each package `"used"`, whether the build takes it. A C library of an optional dependency is pinned by the first build that uses it, or by `dovy update`, and keeps its entry from then on. `dovy add --optional` writes such an entry. `optional` is for `[dependencies]`: a development dependency is already left out of what is not a test, and a script ([18.7](18-tooling.md#187-repl-and-scripts)) has no features to enable one.

Compile-time code reads the build through the prelude: `Feature.enabled("search")`, `Target.os()` (`linux`, `macos`, `ios`, `android`, `windows`, `wasi`, `web`) and `Target.arch()` (`x64`, `arm64`, `wasm32`), `Target.runtime()` (`hosted`, `embedded`, `freestanding`: [23.8](23-targets-and-execution.md)), in a constant, an annotation's argument such as `@Component(when = ...)` (24.4), a `comptime` block, or the condition of a `comptime if` (13.4), which compiles only the branch the build takes: `comptime if Target.os() == "windows" { ... } else { ... }`; they describe the build, so calling them from run-time code is a compile error.

Status: `[features]`, `--features`, `--no-default-features`, `Feature.enabled`, `Target.os()` and `Target.arch()` are implemented, and used by `@Component(when = ...)`. `@When` is implemented on declarations, imports and members, with every condition above (`run/conditional_compilation.dovy`, `errors/conditional_compilation.dovy`). Features of dependencies are implemented in both compilers: `features` and `default-features` of an entry, `key/feature`, the union over dependents and the checks above. Optional dependencies are implemented in both compilers. Imports left out by `@When` are left out of what `dovy` prepares, in both compilers. Not yet: the Python packages that an optional dependency left out declares are still installed, since one resolution pins the packages of the whole graph together.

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

## 12.11 Foreign dependencies

Dovy binds C, C++, Rust, Python, Java and JavaScript libraries ([chapter 15](15-interop.md)). Each comes from the place its own community publishes it, declared in `dovy.toml`, resolved by `dovy`, pinned in the same `dovy.lock` and fetched into the same cache. Nobody has to install a package manager by hand or remember a setup step.

```toml
[c-dependencies]
sqlite3 = { vcpkg = "sqlite3", version = "3.46", header = "sqlite3.h" }          # built for each target
zstd    = { conan = "zstd/1.5.6", header = "zstd.h" }
duckdb  = { git = "github.com/duckdb/duckdb", tag = "v1.1.3", build = "cmake", header = "duckdb.h" }
cuda    = { system = "cudart", version = ">=12.4", header = "cuda_runtime.h", targets = ["linux-x64", "windows-x64"] }
png     = { system = "libpng", install = { brew = "libpng", apt = "libpng-dev", dnf = "libpng-devel" } }

[python]
version = "3.13"                                    # a pinned interpreter that dovy provides; "system" to use the installed one

[python-dependencies]
numpy = ">=2.0"
torch = { version = ">=2.5", index = "https://download.pytorch.org/whl/cu124" }   # served by Dovy's own `ml` where it covers the program (15.10)
pandas = { version = ">=2.2", extras = ["parquet"] }

[java]                                              # optional
mode = "jvm"                                        # ship a Java runtime; by default the libraries are compiled (15.5)

[java-dependencies]
pdfbox = "org.apache.pdfbox:pdfbox:3.0.3"           # Maven Central, with its own dependencies

[rust]
version = "1.100"                                   # a pinned Rust toolchain that dovy provides; "system" uses the installed one

[rust-dependencies]
serde_json = "1.0"                                  # crates.io; bound by the generated bridge of 15.4
tokenizers = { version = "0.21", default-features = false, features = ["onig", "http"] }
geo-index  = { git = "github.com/acme/geo-index", tag = "v0.3.0" }

[go]
version = "1.23.4"                                  # optional: a Go release Go's toolchain management fetches; the installed go otherwise
instantiate = ["slices.Max[[]int]"]                 # optional: instances of generic Go functions and types to bind (15.11)
concurrent = ["net/http.Client"]                    # optional: Go types documented as safe for concurrent use, whose values may cross fibers (15.11)

[go-dependencies]
"github.com/google/uuid" = "v1.6.0"                 # a Go module, from the Go module proxy; bound by the bridge of 15.11
"example.com/mathx"      = { path = "go/mathx" }    # a local module

[js-dependencies]
"chart.js" = "^4.4"                                 # a package of npm, for wasm32-web only (23.5)
shapes     = { path = "js/shapes" }                 # a local one
```

### Where each kind comes from

| Kind | Sources | How `dovy` uses them |
|---|---|---|
| C and C++ | vcpkg (default), Conan, a Git repository or source archive built with CMake, Meson or Make, or the system | vcpkg and Conan run in manifest mode inside `dovy`'s cache, with their registry baseline pinned in the lock file, and build each library for the exact target. Static libraries are preferred, so the result is still one executable (F4) |
| System libraries | Homebrew, apt, dnf, pacman, winget and other system package managers, found through pkg-config or the platform's SDK paths | `dovy` finds an installed library and checks its version. It never installs into the system and never runs `sudo`: when a library is missing, the error prints the exact command for the machine, such as `brew install libpng` or `sudo apt install libpng-dev`, from the `install` table Libraries Windows carries itself are found in its SDK under their Windows names: `system = "sqlite3"` links `winsqlite3` there |
| Python | PyPI or any compatible index, Git, or a path | Versions, extras and markers follow the Python packaging standards. Resolved and installed by uv, which `dovy` provides, into an environment of the project's own ([15.3](15-interop.md#153-python)). Each package resolves to one wheel per target platform, recorded with its hash. Source distributions are built only with `allow-source = true` |
| Java | Maven Central or other Maven repositories | Coordinates resolve with their transitive dependencies using Maven's own mediation rules, so a library gets the versions it was tested with. Jars are verified against the repository's checksums and the lock file. `[java] repositories` names others, asked first |
| Rust | crates.io, another Cargo registry, Git or a path | Resolved by Cargo's resolver and built by Cargo with the toolchain `[rust]` pins, all crates of the program into one static library with the bridge `dovy` generates for the items the program uses ([15.4](15-interop.md#154-rust)). An entry takes Cargo's own keys: `version`, `features`, `default-features`, `git` with `tag`, `branch` or `rev`, `path`, `registry`, `package` for a renamed crate |
| Go | The Go module proxy (`GOPROXY`, proxy.golang.org by default), a version-control host, or a path | Resolved and built by the Go toolchain with minimal version selection, all Go packages of the program into one cgo archive with the bridge `dovy` generates ([15.11](15-interop.md#1511-go)). A value is a module version (`"v1.6.0"`) or `{ version = ... }`, `{ path = ... }` for a local module. `[go] version` pins the Go release, `[go] instantiate` names the instances of generic functions and types to bind. Checksums are `[[foreign]]` entries of kind `go` in `dovy.lock`; `dovy vendor` copies the modules into `vendor/go` |
| JavaScript | npm, or a path | For `wasm32-web`: resolved by npm, pinned with their hashes, and copied beside the generated loader ([23.5](23-targets-and-execution.md#javascript-modules)) |

- **One step.** `dovy add --<kind> <name>` adds any of these: it writes the entry, pins the interpreter or toolchain the kind needs when the manifest has none, resolves, locks, builds or installs, and makes the typed bindings, and prints the `import` to write. Editing `dovy.toml` by hand and building does the same. The kinds are `--c` (vcpkg by default; `--conan`, `--git`, `--url` and `--system` choose another source), `--python`, `--rust`, `--java` and `--js`.
- **Native replacements.** Any foreign entry may carry `native`: the name of the Dovy package that serves it (written by `dovy add`, [15.10](15-interop.md#1510-native-dovy-libraries-first)), `"only"` to refuse the foreign library for anything the native one lacks, or `false` to keep the foreign library. The foreign library is then installed only for the names the program uses that the native package does not cover.
- **The Rust toolchain.** `[rust] version` pins a Rust release, which `dovy` downloads with the standard library of each target into its cache (`~/.dovy/cache/rust`) and records in the lock file as a `[[foreign]]` entry of kind `toolchain`: the exact release and the SHA-256 of its index, which holds the hash of every archive, so that one entry pins it for every host and target. `RUSTUP_DIST_SERVER` names a mirror of Rust's server. Its LLVM is the major version of Dovy's release backend, so release builds optimize across the boundary. `"system"` uses the installed `cargo` and `rustc`.
- **Interpreters and runtimes.** `[python] version` and `[java] jdk` pin a relocatable CPython and a JDK, which `dovy` downloads into its cache like any other dependency and records in the lock file. The release build ships them next to the executable (`lib/cpython/` beside the packages of `lib/python/`), so the target machine needs nothing installed. The JDK that `dovy` fetches is the same for every project of a `dovy` version. A release ships no JVM: GraalVM Native Image compiles the libraries into `lib/java/`; with `mode = "jvm"` that folder holds a Java runtime with only the modules the jars use (15.5). `"system"` uses the installed one instead.
- **C libraries built from Git.** `git` names the repository, with `tag`, `branch` or `rev`; without one, the newest version tag is built. `build` is `cmake`, `meson`, `configure` or `make`, found from the files at the repository's root when not given. `options` are passed as `-D` definitions to CMake and Meson, as `--name=value` to `configure` and as variables to Make: `options = { ZSTD_LEGACY_SUPPORT = false }`. The library is built static and position-independent, installed into its own prefix in the cache, and reused for the same commit, options and target. Its headers are what `import c` reads; its static libraries are linked, all of them or those `libs` names, with the system libraries its pkg-config files ask for. Git submodules are not fetched yet.
- **C libraries from source archives.** `url` names a `.tar.gz`, `.tar.xz`, `.tar` or `.zip` archive over HTTPS, `sha256` the checksum it must have: `lua = { url = "https://www.lua.org/ftp/lua-5.4.7.tar.gz", sha256 = "9fbf5e28...", build = "make" }`. The checksum is written to the lock file, so a changed archive fails the build even when the manifest gives none. A single directory at the top of the archive is left out, and the sources are built as a Git repository's are. `build = "none"` is for an archive that holds the library built already, with its `lib` and `include`: it is unpacked and linked, and must give `sha256`. One entry for each system, limited to it by `targets`, then takes what the library's project publishes.
- **C libraries from vcpkg and Conan.** `vcpkg = "port"` installs the port in manifest mode, with its `features`, at least `version` when given, for the machine's static triplet (`x64-linux`, `arm64-osx`, `x64-windows-static-md`, ...). The registry's commit is the baseline written to the lock file; `VCPKG_ROOT` chooses a vcpkg already installed, and otherwise `dovy` clones and bootstraps its own in `~/.dovy/tools/vcpkg`. `conan = "name/version"` installs the reference and its graph, static and in release, with `options` given to the package (`-o name/*:key=value`), in a Conan home of `dovy`'s own (`~/.dovy/cache/conan`); the lock file lists every reference of the graph with its recipe revision, and later builds install exactly those. Conan is the machine's Conan 2, or one that `dovy` installs with Python's `venv`. Both download sources and binaries, so they run with network access, outside the build sandbox.
- **Private sources.** Private Python indexes, Cargo registries, Maven repositories, vcpkg and Conan registries and npm registries take credentials the same way as Git: the system's credential store, or a token per host in `~/.dovy/config.toml` or the environment. Tokens never reach the lock file.

### Locking

Every foreign artifact is pinned in `dovy.lock`, per target where it differs:

```toml
[[foreign]]
kind     = "python"
name     = "numpy"
version  = "2.1.3"
artifacts = [
    { target = "linux-x64", file = "numpy-2.1.3-cp313-cp313-manylinux_2_17_x86_64.whl", sha256 = "4b9d2..." },
    { target = "macos-arm64", file = "numpy-2.1.3-cp313-cp313-macosx_14_0_arm64.whl", sha256 = "e07c1..." },
]

[[foreign]]
kind     = "rust"
name     = "serde_json"
source   = "registry+https://github.com/rust-lang/crates.io-index"
version  = "1.0.133"
sha256   = "c7fce..."

[[foreign]]
kind     = "maven"
name     = "org.apache.pdfbox:pdfbox"
source   = "maven"
version  = "3.0.3"
sha256   = "a1f5c..."

[[foreign]]
kind     = "c"
name     = "sqlite3"
source   = "vcpkg"
version  = "3.46.1"
baseline = "c82f74667287d3dc386bce81e44964370c91a289"
sha256   = "e2c7a..."                                # the port's source archive

[[foreign]]
kind     = "go"
name     = "github.com/google/uuid"
source   = "go"
version  = "v1.6.0"
sha256   = "h1:NIvaJDMOsjHA8n1jAhLSgzrAzy1Hgr+hNrb57e+94F0="    # Go's hash of the module's files
gomod    = "h1:TIyPZe4MgqvfeYDBFedMoGGpEw/LqOeaOT+nhxU+yHo="    # and of its go.mod
```

A Go module has one entry per version Go's `go.sum` names, the modules Go only read the `go.mod` of included, with Go's own `h1:` hashes ([15.11](15-interop.md#1511-go)).

Every crate of the Cargo graph has its own entry, which `dovy` writes back into the bridge crate's `Cargo.lock` before each build, so Cargo builds exactly the locked graph. A checksum mismatch fails the build, as for Dovy packages. `dovy fetch`, `dovy vendor` and `--offline` cover foreign artifacts too: `vendor/` then holds wheels, jars, source archives and interpreters, everything except system libraries, which are checked but never copied.

### Targets and cross-compilation

Each foreign dependency is resolved for every target the build asks for, and the answer is known before any code is compiled.

| Kind | Native targets, cross-compiled | `wasm32-wasi` | `wasm32-web` |
|---|---|---|---|
| C and C++ from vcpkg, Conan, Git or archives | Built for the target with the bundled toolchain | Built for WebAssembly with the bundled WASI sysroot, if the library builds there | Same as `wasm32-wasi`, without threads or sockets |
| System libraries | Only for the host, or with `--sysroot` pointing at the target's files | Not available | Not available |
| Python | Wheels for the target's platform tag | CPython for WASI with pure-Python wheels only | Not available |
| Java | Linux, macOS and Windows, on the machine the program is for | Not available | Not available |
| Rust | Built for the target | Built for WebAssembly | Built for WebAssembly |
| JavaScript | Not available | Not available | Bundled |

- **`targets`** on a dependency restricts it to some targets, and code that uses it is excluded on the others with `@When` ([12.7](#127-features-and-conditional-compilation)).
- **Clear failure.** If a build for a target needs a foreign dependency that cannot exist there, such as a JVM on WebAssembly, a wheel with no build for `linux-arm64`, or a system library while cross-compiling, `dovy` stops before compiling and prints one table: the dependency, the target, the reason, and the two fixes (restrict it with `targets` and `@When`, or choose another source). Nothing fails later at run time.

### Safety

- Fetching and resolving foreign dependencies never runs their code.
- Building C, C++ and Rust sources, and Python source distributions where allowed, runs their build systems. They run with no network access and may write only to their build directory, using the operating system's sandbox where it has one (namespaces on Linux, the sandbox on macOS, job objects and AppContainer on Windows).
- `dovy audit` checks foreign packages against their ecosystems' advisory databases as well, and lists every foreign dependency with its source and licence.
- Status of foreign dependencies:
  - C libraries: system ones, and from Git or source archives (CMake, Meson, `configure`, Make), vcpkg and Conan. They are locked as `[[foreign]]` entries, moved by `dovy update`, and built for every native target ([23.4](23-targets-and-execution.md#234-cross-compilation)). `targets = [...]` limits one to some targets.
  - On Windows, CMake, Meson and vcpkg build with MSVC.
  - Builds from Git and archives run without network on Linux and macOS.
  - Python: `[python] version = "3.13"` pins a relocatable CPython, downloaded once and locked with its hash per target. A release build ships it next to the executable, so the machine it runs on needs no Python. `"system"` uses the installed one.
  - `[python-dependencies]` installs wheels with uv into a private environment, each locked with its hash, one wheel per target. A package with no wheel for a target stops the build with a clear message.
  - Java: `[java-dependencies]` resolves from Maven's repositories, and `dovy.lock` pins each package with its SHA-256.
  - JavaScript, for `wasm32-web`: `[js-dependencies]`, with npm.
  - Not yet: `dovy audit`, and `native` on entries other than those of `[python-dependencies]` (15.10).


---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
