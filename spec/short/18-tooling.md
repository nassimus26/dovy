# 18. Short versions

## Intro

One command, `dovy`, creates a project, builds it, runs it, tests it, formats it and publishes it. Editors use it too.

## 18.1

| Command | What it does |
|---|---|
| `dovy new NAME` | Creates a project |
| `dovy run` | Builds and runs it; `dovy run file.dovy` runs one file |
| `dovy test` | Runs the tests |
| `dovy build --release` | Makes the fast executable to ship |
| `dovy check` | Finds errors without building |
| `dovy fmt` | Formats the code |
| `dovy add NAME` | Adds a library |

## 18.2

{example}

- An error shows where the problem is, why, and often how to fix it.
- `dovy fix` applies the suggested corrections.
- `dovy check --json` gives the same messages to other tools.

## 18.3

`dovy fmt` has one style and no options, so nobody argues about it. It keeps your line breaks, sorts the imports, and never changes what the code does.

## 18.4

| Level | What happens |
|---|---|
| Error | The code does not compile |
| Warning | Shown by every build |
| Suggestion | Shown by `dovy lint` |

Silence one with `@Suppress("name")`, or for the whole project in `dovy.toml`.

## 18.5

VS Code, IntelliJ, Neovim, Zed and others share the same support: completion, navigation, renaming, errors as you type, and quick fixes.

## The IntelliJ platform plugin

The plugin for IntelliJ IDEA and Android Studio adds colours, completion, run buttons next to `main` and each test, and the debugger.

## 18.6

{example}

Write `///` above a declaration, and `dovy doc` makes a website you can search. `dovy test` runs the examples in it, so they stay correct.

## 18.7

- `dovy repl` runs what you type, line by line.
- `dovy run file.dovy` runs a single file, with no project.

## 18.8

Import an OpenAPI description, and the compiler writes the types and the client for you:

{example}

You get the types of the API, a client to call it, and what you need to serve it.

## 18.10

Dovy keeps what it has already compiled, and shares it between your projects. Only what changed is compiled again.

## 18.12

A release build also writes the list of everything it contains, in a standard format (CycloneDX or SPDX). The same source always gives the same list.
