# 12. Short versions

## Intro

How a project is laid out, how to import code, and how to add libraries, written in Dovy or in another language.

## 12.2

{example}

- Imports are at the top of a file, and apply to that file.
- The basics, such as `String`, `List`, `Result` and `print`, need no import.
- An unused import is a warning.

## 12.3

`dovy.toml` describes the project: its name, its version, and what it depends on.

{example}

## Modules

`[modules]` says which parts of a large program may use which others. An import that is not allowed is a compile error.

{example}

## Declaring a dependency

A dependency is a Git repository. `dovy add github.com/acme/orm` writes it for you:

{example}

Choose a `version`, a `tag`, a `branch` or a `rev`. With none, you get the newest version.

## Versions are Git tags

The tag `v1.4.2` is version 1.4.2.

{table}

## Resolution

Dovy picks the newest version that everybody in the project accepts. If there is none, the error explains who asks for what.

## The lock file

`dovy.lock` records the exact version of everything, so that each machine builds the same program. Commit it. If somebody moves a tag, the build stops and tells you.

## Cache, offline builds and vendoring

- `dovy fetch` downloads everything once, and `dovy build --offline` then needs no network.
- `dovy vendor` copies the dependencies into `vendor/`, to keep them with your code.
- Git does not have to be installed.

## Private repositories

Dovy uses the login that `git` already has on your machine, or your SSH keys. On a build server, set `DOVY_GIT_TOKEN`.

## Overriding a dependency

`[patch]` replaces a package everywhere, for example with your own corrected copy:

{example}

## Commands

| Command | What it does |
|---|---|
| `dovy add NAME` | Adds a library. `--python pandas`, `--rust serde_json` or `--c sqlite3` for another language |
| `dovy search WORDS` | Finds a package |
| `dovy update` | Moves to the newest versions allowed |
| `dovy remove NAME` | Removes it |

## The registry

The registry gives packages a short name: `json = "1.2"`. It is a public Git repository that lists them, so there is no server to depend on.

## 12.5

A project gives a program by default. `[lib] type` in `dovy.toml` makes something else of it:

| `type` | You get |
|---|---|
| none, with `src/main.dovy` | One executable |
| none, with `src/lib.dovy` | A package for other Dovy projects |
| `"c"` | A C library with its header |
| `"python"` | A module that Python imports |
| `"java"` | A jar |

## 12.6

A workspace builds several projects together, with one lock file:

{example}

A library is then the same version in every program.

## 12.7

`@When` keeps a declaration only on some systems, or when an option is on:

{example}

## Features of dependencies

A package can offer options, called features. You turn them on where you declare it: `features = ["tls"]`. Its default ones are on unless you write `default-features = false`.

## 12.11

Libraries in C, C++, Rust, Go and Python are declared in `dovy.toml` too, and downloaded, checked and locked like Dovy packages.

{example}

## Where each kind comes from

- **C and C++:** vcpkg, Conan, a Git repository, or the system.
- **Python:** PyPI.
- **Rust:** crates.io.
- **Go:** the module's own repository.

## Locking

`dovy.lock` also records each foreign library, with a checksum. If a file does not match, the build stops.

## Targets and cross-compilation

A C or a Rust library is built for each system you target. A Python package needs a wheel for that system. Dovy checks this before it compiles anything.

## Safety

- Downloading a library never runs its code.
- Building a C, C++ or Rust library does run its build system.
- `dovy audit` tells you about known security problems, and lists the licences.
