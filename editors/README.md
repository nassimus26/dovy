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

## VS Code

Needs Node.js 20 or newer.

```sh
cd editors/vscode
npm install
npm run compile            # copies the shared grammar and icons, type-checks, bundles out/extension.js
npm test                   # the grammar through VS Code's TextMate engine, and the LSP round trip
npm run package            # dovy.vsix
code --install-extension dovy.vsix
```

To work on the extension, open `editors/vscode` in VS Code and press F5 after `npm run compile` (or run `npm run watch`).

What it does: highlighting, `dovy lsp`, a `dovy` debug type over `dovy dap` (F5 on a `.dovy` file debugs it without a `launch.json`), tasks to build, run, test and check each project with a `dovy.toml` with a problem matcher, and Run and Debug buttons on `.dovy` editors. Settings: `dovy.path`, `dovy.server.enable`, `dovy.server.extraEnv`, `dovy.trace.server`. Dovy: Select Toolchain (or the version in the status bar) lists the releases of Dovy and downloads one.
