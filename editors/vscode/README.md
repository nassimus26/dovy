# Dovy for Visual Studio Code

Support for the [Dovy](https://github.com/nassimus26/dovy) programming language. The extension holds no compiler: every answer comes from the `dovy` binary, so the editor and a build never disagree.

- **Highlighting** of `.dovy` files, and of `dovy` code blocks in Markdown, from a TextMate grammar.
- **The language server**, `dovy lsp`: errors and lints as you type with quick fixes, completion, hover, go to definition, references, rename, refactorings, formatting, inlay hints, semantic highlighting, call and type hierarchies.
- **Remove Useless Tests**: takes the tests whose answer is already known out of the file. To do it at each save, set `"editor.codeActionsOnSave": { "source.fixAll.dovy": "explicit" }`.
- **Run Current File** and **Debug** run the project of the file, which starts at `src/main.dovy`, so a file may use the project's packages. Another file with a `main` of its own, or one outside `src`, runs alone.
- **Debugging** through `dovy dap`, which builds the program and drives LLVM's `lldb-dap`: breakpoints, stepping, variables. F5 on a `.dovy` file debugs it without a `launch.json`.
- **Run with Profiling**, on macOS and Linux: where a program spends its time and memory, as a call tree, a flame graph and tables that open the source.
- **Tasks** to build, run, test and check each project with a `dovy.toml`, with errors linked to their lines.
- **Test Explorer**: every `test "name"` block in the workspace, run with `dovy test --format teamcity`; failures show the assertion and its values at the test.

## Run with Profiling

**Dovy: Run Current File with Profiling** stands beside Run and Debug, in the menu of the run button and in the command palette. It works on macOS and Linux with Dovy 0.5.8 or later, and on Windows with a version after 0.5.8; with an older one it says so before building anything. It records the processor's time; **Run Current File with Profiling, Choosing What to Record…** asks for the processor's time, the wall time, the memory, or the locks and waits. In the Test Explorer, **Run with Profiling** records the tests you choose.

1. The program is built as `dovy build --release` does: the whole project for a file in its `src`, else the file alone. Only when LLVM's tools are missing is the dev build measured, and you are told; the result always names the build.
2. It runs in a terminal under `dovy profile`, until it ends or you stop it: a click on **Profiling** in the status bar, **Dovy: Stop Profiling**, Ctrl-C, or closing the terminal. What was recorded until then is kept, in `target/profile/` of the project, or in the extension's storage for a file of no project.
3. The result opens: the flame graph, then the call tree from `main` with the total time, the share and the own time of each call, the functions and the lines. A click on a row, or moving to it with the arrow keys, shows its method in an editor beside the recording: in your code, in your packages and in Dovy's library; a row of Lines shows the line. A double-click, or F4 or Cmd/Ctrl-Down, goes into the source. In the flame graph a click enlarges a frame and selects its row, and a double-click goes into its source. **Your code only** leaves out the library's frames, and **Compare With…** shows each function's change since another recording.

The times are estimates from samples, 999 a second for the processor's time: a call that took less than a few milliseconds in all may not show, and the processor's time of a program on several cores can be longer than its run. Any `.dovyrec` file opens in the same view. It needs Dovy 0.5.8 or later, with `dovy-monitor` beside `dovy` (the release archives have it) or named by `DOVY_MONITOR`.

## Recording in the debugger

With a version of Dovy after 0.5.8, the debug toolbar has a flame button, **Dovy: Record the Debugged Program…**, which asks what to record, and then a button that stops the recording and opens it. The time the program is stopped at a breakpoint does not count. Start and stop the recording while the program runs: while it is stopped you are told to let it continue. A program that ends before its recording is stopped loses it. The debugger runs a dev build and each sample passes through it, so measure how long things take with Run with Profiling. With an older `dovy` the button is not there.

To debug a program that runs already, add a configuration with `"request": "attach"` and its process id as `"pid"`.

## The times of the last recording in the sources

With a version of Dovy after 0.5.8, each line that the last recording measured shows its share at its end, such as `62.0% · 1.24 s`, or the bytes it allocated: the line with what it calls. A line changed since the program was built shows nothing. They are inlay hints of the language server. **Dovy: Show or Hide the Times of the Last Recording**, or the setting `dovy.profiling.lineTimes`, hides them.

## Toolchains

**Dovy: Select Toolchain**, or a click on the Dovy version in the status bar, lists the toolchains on this machine (downloaded into `~/.dovy/toolchains`, the `dovy` on the `PATH`, local builds of the compiler) and every release of Dovy from GitHub and the dovy.cc mirror, with its date and size and whether it fits the project's `dovy.toml` (`[package] dovy`). Choosing a release downloads it with progress, checks its SHA-256 and sets `dovy.path`; the trash button deletes a downloaded one, and the eye button shows pre-releases and nightly builds. The folder is shared with the IntelliJ plugin and `dovy toolchain`. When no `dovy` runs, or its version does not fit `dovy.toml`, a notification offers the list.

## Settings

| Setting | Meaning |
|---|---|
| `dovy.path` | Path to the `dovy` binary; empty means `dovy` on the `PATH` |
| `dovy.server.enable` | Start the language server |
| `dovy.server.extraEnv` | Environment variables for `dovy lsp` and `dovy dap`, such as `DOVY_LLDB_DAP` |
| `dovy.profiling.lineTimes` | Show the times of the last recording at the ends of the lines |
| `dovy.trace.server` | Trace the language server's messages in the Dovy output |
