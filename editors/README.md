# Editor plugins

Dovy's editor support is two clients of the `dovy` binary: `dovy lsp` answers everything about the code and `dovy dap` debugs it (chapter [18.5](../spec/18-tooling.md#185-editor-support)). Neither plugin holds a compiler.

| Directory | What |
|---|---|
| `grammar/` | The TextMate grammar and language configuration, the one source both plugins use |
| `icons/` | The file icon, light and dark |
| `intellij/` | The plugin for Android Studio and IntelliJ IDEA |
| `vscode/` | The extension for VS Code |
| `test/lsp-roundtrip.mjs` | Drives `dovy lsp` over stdio as an editor does, with no editor |

Build `dovy` first, and put it on the `PATH` or point each plugin's settings at it:

```sh
cargo build --release -p dovy_cli        # target/release/dovy
node editors/test/lsp-roundtrip.mjs      # the language server round trip
```

Debugging needs LLVM's `lldb-dap`: `dovy dap` finds it through `DOVY_LLDB_DAP`, the `PATH`, or Xcode on macOS.

## IntelliJ platform (Android Studio, IntelliJ IDEA)

Needs a JDK to run Gradle (21 or newer); the Java 21 toolchain the platform asks for is downloaded if missing. By default the plugin builds against the Android Studio installed at `/Applications/Android Studio.app` (`platformLocalPath` in `intellij/gradle.properties`); change that path to build against another Android Studio or IntelliJ IDEA of build 261 or later.

```sh
cd editors/intellij
./gradlew buildPlugin      # build/distributions/dovy-intellij-0.1.0.zip
./gradlew test             # the lexer, the plugin in a headless IDE, the DAP client against dovy dap
./gradlew verifyPlugin     # the plugin verifier against the same IDE
./gradlew runIde           # a sandboxed IDE with the plugin installed
```

Install: Settings > Plugins > the gear > Install Plugin from Disk, and choose the zip. Then Settings > Languages & Frameworks > Dovy lists the toolchains (downloaded, on the `PATH`, local builds), with **+** to download a release of Dovy from the list of releases, and chooses the one for the IDE and for the project; it also sets the path to `lldb-dap`. Tools > Download Dovy Toolchain… opens the same list.

What it does: highlighting from the shared grammar, `dovy lsp` through the platform's LSP client, run configurations for `dovy run`, `build`, `test` and `check` (from the gutter icons on `main` and on each `test`, or from the context menu of a file or project), links from errors to their lines, and the Debug button on a `run` configuration through `dovy dap`.

Run with Profiling stands beside Run and Debug, in the toolbar's menu (⋮), on the gutter icons and in the run configuration's menu, for `run` and `test` configurations. It works on macOS and Linux with Dovy 0.5.8 or later, and on Windows with a version after 0.5.8; with an older one it says so before building anything. It records the processor's time, the wall time, the memory, or the locks and waits:

1. It builds the program as `dovy build --release` does. Only when LLVM's tools are missing does it measure the dev build, and it says so; the result always names the build.
2. It starts the program with `dovy profile KIND -- PROGRAM`, which records it until it ends or Stop is pressed. The recording goes to `target/profile/` of the project, which version control leaves out, or to the IDE's system folder for a file of no project.
3. It opens the result: the flame graph, then the call tree from `main` with the total time, the share and the own time of each call, the functions and the lines. A click on a row, or moving to it with the arrow keys, shows its method in an editor beside the recording: in your code, in your packages and in Dovy's library; a row of Lines shows the line. A double-click, or Jump to Source (F4, Cmd/Ctrl-Down), goes into the source. In the flame graph a click enlarges a frame and selects its row, and a double-click goes into its source. Your code only leaves out the library's frames, and Compare With… shows each function's change since another recording.

The times are estimates from samples, 999 a second for the processor's time: a call that took less than a few milliseconds in all may not show, and the processor's time of a program on several cores can be longer than its run. Any `.dovyrec` file opens in the same view. It needs Dovy 0.5.8 or later, with `dovy-monitor` beside `dovy` (the release archives have it) or named by `DOVY_MONITOR`.

With a version of Dovy after 0.5.8:

- The debugger's toolbar has **Record the Debugged Program**, with the same four kinds, and **Stop the Recording and Show It**. The time the program is stopped does not count. Both work while the program runs: at a breakpoint a notification says to let it continue. With an older `dovy` the buttons are not there.
- Each source line that the last recording measured shows its share at its end, from `dovy lsp`. A line changed since the program was built shows nothing. Tools > **Show Times of the Last Recording in Sources** hides them.

## VS Code

Needs Node.js 20 or newer.

```sh
cd editors/vscode
npm install
npm run compile            # copies the shared grammar and icons, type-checks, bundles out/extension.js
npm test                   # the grammar, the readers of what dovy prints, a recording (with DOVY set), the LSP round trip
npm run package            # dovy.vsix
code --install-extension dovy.vsix
```

To work on the extension, open `editors/vscode` in VS Code and press F5 after `npm run compile` (or run `npm run watch`).

What it does: highlighting, `dovy lsp`, a `dovy` debug type over `dovy dap` (F5 on a `.dovy` file debugs it without a `launch.json`), tasks to build, run, test and check each project with a `dovy.toml` with a problem matcher, and Run, Debug and Run with Profiling buttons on `.dovy` editors. Run with Profiling records and shows what the IntelliJ plugin does (its [README](vscode/README.md#run-with-profiling) has the details); both only show what `dovy profile export` works out, and VS Code shows its page as it is. Recording in the debugger and the times at the ends of the lines are the same in both too. Settings: `dovy.path`, `dovy.server.enable`, `dovy.server.extraEnv`, `dovy.profiling.lineTimes`, `dovy.trace.server`. Dovy: Select Toolchain (or the version in the status bar) lists the releases of Dovy and downloads one.
