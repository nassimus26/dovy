# Dovy for Visual Studio Code

Support for the [Dovy](https://github.com/nassimus26/dovy) programming language. The extension holds no compiler: every answer comes from the `dovy` binary, so the editor and a build never disagree.

- **Highlighting** of `.dovy` files, and of `dovy` code blocks in Markdown, from a TextMate grammar.
- **The language server**, `dovy lsp`: errors and lints as you type with quick fixes, completion, hover, go to definition, references, rename, refactorings, formatting, inlay hints, semantic highlighting, call and type hierarchies.
- **Remove Useless Tests**: takes the tests whose answer is already known out of the file. To do it at each save, set `"editor.codeActionsOnSave": { "source.fixAll.dovy": "explicit" }`.
- **Debugging** through `dovy dap`, which builds the program and drives LLVM's `lldb-dap`: breakpoints, stepping, variables. F5 on a `.dovy` file debugs it without a `launch.json`.
- **Tasks** to build, run, test and check each project with a `dovy.toml`, with errors linked to their lines.
- **Test Explorer**: every `test "name"` block in the workspace, run with `dovy test --format teamcity`; failures show the assertion and its values at the test.

## Toolchains

**Dovy: Select Toolchain**, or a click on the Dovy version in the status bar, lists the toolchains on this machine (downloaded into `~/.dovy/toolchains`, the `dovy` on the `PATH`, local builds of the compiler) and every release of Dovy from GitHub and the dovy.cc mirror, with its date and size and whether it fits the project's `dovy.toml` (`[package] dovy`). Choosing a release downloads it with progress, checks its SHA-256 and sets `dovy.path`; the trash button deletes a downloaded one, and the eye button shows pre-releases and nightly builds. The folder is shared with the IntelliJ plugin and `dovy toolchain`. When no `dovy` runs, or its version does not fit `dovy.toml`, a notification offers the list.

## Settings

| Setting | Meaning |
|---|---|
| `dovy.path` | Path to the `dovy` binary; empty means `dovy` on the `PATH` |
| `dovy.server.enable` | Start the language server |
| `dovy.server.extraEnv` | Environment variables for `dovy lsp` and `dovy dap`, such as `DOVY_LLDB_DAP` |
| `dovy.trace.server` | Trace the language server's messages in the Dovy output |
