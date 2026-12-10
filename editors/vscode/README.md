# Dovy for Visual Studio Code

Support for the [Dovy](https://github.com/nassimus26/dovy) programming language. The extension holds no compiler: every answer comes from the `dovy` binary, so the editor and a build never disagree.

- **Highlighting** of `.dovy` files, and of `dovy` code blocks in Markdown, from a TextMate grammar.
- **The language server**, `dovy lsp`: errors and lints as you type with quick fixes, completion, hover, go to definition, references, rename, refactorings, formatting, inlay hints, semantic highlighting, call and type hierarchies.
- **Debugging** through `dovy dap`, which builds the program and drives LLVM's `lldb-dap`: breakpoints, stepping, variables. F5 on a `.dovy` file debugs it without a `launch.json`.
- **Tasks** to build, run, test and check each project with a `dovy.toml`, with errors linked to their lines.
- **Test Explorer**: every `test "name"` block in the workspace, run with `dovy test --format teamcity`; failures show the assertion and its values at the test.

## Settings

| Setting | Meaning |
|---|---|
| `dovy.path` | Path to the `dovy` binary; empty means `dovy` on the `PATH` |
| `dovy.server.enable` | Start the language server |
| `dovy.server.extraEnv` | Environment variables for `dovy lsp` and `dovy dap`, such as `DOVY_LLDB_DAP` |
| `dovy.trace.server` | Trace the language server's messages in the Dovy output |
