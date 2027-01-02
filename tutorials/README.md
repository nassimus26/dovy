# Dovy tutorials

Eighteen short lessons, one level each, from your first program to concurrency, multithreading, AI, user interfaces, calling Go, scripting and web pages, notebooks, and background jobs. They are also on the website, at [dovy.cc/tutorials](https://dovy.cc/tutorials/index.html).

1. [Hello, Dovy](01-hello-dovy.md): **Level 1 · Beginner.** You install the `dovy` tool, create a project, run your first program, and learn how a Dovy program starts.
2. [Values and types](02-values-and-types.md): **Level 2 · Beginner.** Numbers, text, truth values, conversions, and values that may be missing.
3. [Functions and control flow](03-functions-and-control-flow.md): **Level 3 · Beginner.** Functions with default and named arguments, `if` as a value, loops, and `match`.
4. [Collections](04-collections.md): **Level 4 · Beginner.** Lists, maps and sets, and the operations that make loops shorter.
5. [Your own types](05-your-own-types.md): **Level 5 · Intermediate.** Values, classes and enums: the three ways to define a type, and when to use each.
6. [Traits and generics](06-traits-and-generics.md): **Level 6 · Intermediate.** Sharing behaviour between types with traits, writing code once for many types with generics, operators, and extensions.
7. [Errors and resources](07-errors-and-resources.md): **Level 7 · Intermediate.** Errors you expect, as values; bugs, as failures; and resources that close themselves.
8. [Closures and pipelines](08-closures-and-pipelines.md): **Level 8 · Intermediate.** Functions as values, closures that remember their variables, and data processed in readable chains.
9. [Projects, packages and tests](09-projects-packages-and-tests.md): **Level 9 · Intermediate.** Splitting a program into packages, making names public, and testing it with `dovy test`.
10. [Dependencies](10-dependencies.md): **Level 10 · Intermediate.** Using other people's packages, and your own, with the package manager built into `dovy`.
11. [Concurrency](11-concurrency.md): **Level 11 · Advanced.** Doing several things at once with tasks, channels, timeouts and `select`.
12. [Multithreading](12-multithreading.md): **Level 12 · Advanced.** Using every core: parallel work, shared state that cannot race, and fast builds.
13. [Artificial intelligence](13-artificial-intelligence.md): **Level 13 · Advanced.** Tensors, gradients the compiler writes, and training a network.
14. [User interfaces with Dovy-UI](14-user-interfaces.md): **Level 14 · Advanced.** One interface for macOS, Windows, Linux, iOS, Android and the web, adapting from a phone to a wide desktop window.
15. [Calling Go](15-calling-go.md): **Level 15 · Advanced.** Using Go's standard library and Go modules from Dovy, with types the compiler checks, and Dovy libraries from Go.
16. [Scripting and web pages](16-scripting-and-web-pages.md): **Level 16 · Advanced.** Running Dovy scripts inside your own program, with the sandbox and limits you choose, and serving a folder of `.dovy` pages as PHP hosting serves `.php` files.
17. [Notebooks](17-notebooks.md): **Level 17 · Intermediate.** Dovy in Jupyter: cells that run once, values, open files and running tasks that stay between them, and code you change as you go.
18. [Background jobs](18-background-jobs.md): **Level 18 · Advanced.** Work done later, once, even when the program stops: saved with your data, retried, and run on a schedule.

The code of every tutorial is in [`code/`](code), one directory per tutorial, ready to run with `dovy run`. The test `src/compiler-rs/dovy_cli/tests/tutorials.rs` runs every example and checks that its output is the one the tutorial shows, so the tutorials stay true as the compiler changes. Pages marked **Under development** show features that are designed but not compiled yet.

---

The tutorials and their code are licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification and the documentation.
