# Dependencies

**Level 10 · Intermediate.** Using other people's packages, and your own, with the package manager built into `dovy`.

There is no separate package manager to install: `dovy` itself adds, resolves, locks and downloads dependencies. Dovy packages come from Git repositories, addressed by their URL, with version numbers taken from the repositories' tags.

## A dependency of your own

Start with two projects side by side: a library, `greetings`, and a program, `app`.

```bash
dovy new greetings
dovy new app
```

A library needs no `main`, only public declarations:

```kotlin dovy
// file: greetings/src/main.dovy
// A library: no main, only public functions.

pub fun hello(name: String): String = "Hello, $name, from a dependency"
```

```kotlin dovy
// file: app/src/main.dovy
import greetings

fun main() {
    print(greetings.hello("Ada"))
}
```

Add the library to `app` by its path, then run:

```text
app$ dovy add --path ../greetings
Added greetings
```

```text
app$ dovy run
Hello, Ada, from a dependency
```

`dovy add` wrote the dependency into `app/dovy.toml`:

```toml
[dependencies]
greetings = { path = "../greetings" }
```

The key, `greetings`, is the name the code imports.

## Dependencies from Git

A published package is added by its repository and a version requirement:

```bash
dovy add github.com/acme/orm@0.9
dovy add github.com/acme/tools --branch main
dovy add github.com/acme/testkit@1.2 --dev
```

```toml
[dependencies]
orm   = "github.com/acme/orm@0.9"                              # newest tag compatible with 0.9
tools = { git = "github.com/acme/tools", branch = "main" }     # follows a branch
core  = { git = "github.com/acme/platform", dir = "packages/core", version = "2" }

[dev-dependencies]
testkit = "github.com/acme/testkit@1.2"                         # for tests only
```

- **Versions are Git tags.** A tag `v1.4.2` (or `1.4.2`) is version 1.4.2. `"1.4"` means at least 1.4.0 and below 2.0.0; before 1.0, `"0.9"` means below 0.10.0. `"=1.4.2"` pins one version.
- **Any Git host works**: GitHub, GitLab, Bitbucket or your own server, over HTTPS or SSH for private repositories.
- **The resolver** picks, for each package, the newest version that satisfies every requirement in the whole graph, and explains the conflict as a chain when none does.

## The lock file

The first build writes `dovy.lock`: the exact commit and checksum of every dependency. Commit it. Every later build, on any machine, uses exactly those versions, until you ask for newer ones.

In a [workspace](../spec/12-modules-and-packages.md#126-workspaces), several projects under one `dovy.toml`, there is one `dovy.lock`, at the workspace's root. A library that several of its programs use is locked at one version for all of them, so they never drift apart.

| Command | What it does |
|---|---|
| `dovy add <repo>@<version>` | Adds a dependency (`--path`, `--branch`, `--tag`, `--rev`, `--dev`, `--features`, `--optional`) |
| `dovy remove <name>` | Removes it |
| `dovy update [name]` | Moves to the newest versions the requirements allow, and rewrites the lock file |
| `dovy outdated` | Shows the locked, allowed and newest version of each dependency |
| `dovy tree` | Shows the dependency graph |
| `dovy why <name>` | Shows which packages bring a dependency in |
| `dovy fetch` | Downloads everything locked, for offline work (`--offline` then uses only the cache) |
| `dovy vendor` | Copies every dependency's source into `vendor/` |

## Optional parts of a library

A library can keep parts of itself optional, as *features* named in its `dovy.toml`, so a program pays only for what it uses. You ask for them where you declare the dependency:

```toml
[dependencies]
postgres = { version = "0.9", features = ["tls"] }         # what it enables by default, and `tls`
json     = { version = "1.4", default-features = false }   # only what you ask for
```

`dovy add postgres --features tls` writes the first line. In the library, the optional code sits behind `@When(feature = "tls")`, and its manifest declares the feature:

```toml
[features]
default = ["pool"]
pool = []
tls = []
```

A library is compiled once for the whole program, with every feature that any package asks of it. Asking for a feature it does not have is an error that lists the ones it has.

A dependency can itself be optional. `redis = { version = "2.0", optional = true }` (`dovy add redis --optional`) stays out of the build until someone asks for the feature `redis`, with `--features redis` or from another feature. The code that needs it, its `import` included, goes under `@When(feature = "redis")`. `dovy tree` marks it `(optional, left out)` until then.

## Libraries from other languages

Dovy calls C, Python and Java libraries directly, and `dovy.toml` declares them in their own sections. `dovy` resolves and pins them in the same lock file:

```toml
[c-dependencies]
sqlite3 = { vcpkg = "sqlite3", version = "3.46", header = "sqlite3.h" }

[python-dependencies]
numpy = ">=2.0"
```

Python packages are installed into a private environment of the project and shipped next to the executable by release builds. System C libraries are never installed for you: `dovy` prints the `brew` or `apt` command to run.

Previous: [Projects, packages and tests](09-projects-packages-and-tests.md) · Next: [Concurrency](11-concurrency.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
