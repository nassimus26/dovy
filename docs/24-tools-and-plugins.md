# Tools and plugins

Download the `dovy` command and the editor plugins from the [latest GitHub Release](https://github.com/nassimus26/dovy/releases/latest): the `dovy` binary for macOS, Linux and Windows, the extension for VS Code, and the plugin for Android Studio and IntelliJ IDEA. The plugins are clients of `dovy`: `dovy lsp` answers everything about the code and `dovy dap` debugs it, so install `dovy` first. Every release is built from a tag on GitHub by the release workflow, and `SHA256SUMS` lists the checksum of each file.

## Downloads

| What | File | For |
|---|---|---|
| `dovy` for macOS on Apple silicon | [dovy-macos-arm64.tar.gz](https://github.com/nassimus26/dovy/releases/latest/download/dovy-macos-arm64.tar.gz) | macOS 13 or newer, M1 and later |
| `dovy` for macOS on Intel | [dovy-macos-x64.tar.gz](https://github.com/nassimus26/dovy/releases/latest/download/dovy-macos-x64.tar.gz) | macOS 13 or newer |
| `dovy` for Linux x86-64 | [dovy-linux-x64.tar.gz](https://github.com/nassimus26/dovy/releases/latest/download/dovy-linux-x64.tar.gz) | glibc 2.35 or newer |
| `dovy` for Linux on Arm | [dovy-linux-arm64.tar.gz](https://github.com/nassimus26/dovy/releases/latest/download/dovy-linux-arm64.tar.gz) | glibc 2.35 or newer |
| `dovy` for Windows x86-64 | [dovy-windows-x64.zip](https://github.com/nassimus26/dovy/releases/latest/download/dovy-windows-x64.zip) | Windows 10 or newer |
| `dovy` for Windows on Arm | [dovy-windows-arm64.zip](https://github.com/nassimus26/dovy/releases/latest/download/dovy-windows-arm64.zip) | Windows 11 |
| VS Code extension | [dovy.vsix](https://github.com/nassimus26/dovy/releases/latest/download/dovy.vsix) | VS Code 1.91 or newer, and editors that install VSIX files |
| Android Studio and IntelliJ IDEA plugin | [dovy-intellij.zip](https://github.com/nassimus26/dovy/releases/latest/download/dovy-intellij.zip) | Android Studio 2026.1 and IntelliJ IDEA 2026.1 (build 261) or newer |
| Checksums | [SHA256SUMS](https://github.com/nassimus26/dovy/releases/latest/download/SHA256SUMS) | `shasum -a 256 -c SHA256SUMS --ignore-missing` |

Older versions, and the notes of each release, are on the [releases page](https://github.com/nassimus26/dovy/releases). The plugins are not yet on the VS Code Marketplace or the JetBrains Marketplace; until they are, install them from these files as below.

## The dovy command

Unpack the archive and put `dovy` on your `PATH`; `~/.dovy/bin` is a good place for it, and the IntelliJ plugin looks there even when it is not on the `PATH`:

```sh
mkdir -p ~/.dovy/bin
tar -xzf dovy-macos-arm64.tar.gz
mv dovy-macos-arm64/dovy ~/.dovy/bin/
export PATH="$HOME/.dovy/bin:$PATH"     # add this line to ~/.zshrc or ~/.bashrc
dovy --version
```

On macOS, a binary downloaded with a browser is quarantined until it is allowed: run `xattr -d com.apple.quarantine ~/.dovy/bin/dovy` once. On Windows, unzip `dovy.exe` into a folder such as `%USERPROFILE%\.dovy\bin` and add that folder to the `Path` in the environment variables.

`dovy` carries the standard library and the runtime. `dovy build` links native programs with your platform's C toolchain: Xcode's command line tools on macOS (`xcode-select --install`), `clang` or `gcc` on Linux, and the Visual Studio build tools or LLVM on Windows. Debugging needs LLVM's `lldb-dap`, which `dovy dap` finds through `DOVY_LLDB_DAP`, the `PATH`, or Xcode on macOS. Then follow [Getting started](01-getting-started.md).

## VS Code

Download `dovy.vsix`, then in VS Code open the Extensions view, choose the `...` menu at its top, then **Install from VSIX...**, and pick the file. From a terminal:

```sh
code --install-extension dovy.vsix
```

The extension runs the `dovy` on the `PATH`; the `dovy.path` setting names another one, such as `~/.dovy/bin/dovy`. It colours Dovy code, runs `dovy lsp` for errors, completion, navigation and formatting, debugs with F5 through `dovy dap` (no `launch.json` needed for a single file), and adds tasks to build, run, test and check each project with a `dovy.toml`. Its other settings are `dovy.server.enable`, `dovy.server.extraEnv` and `dovy.trace.server`.

To update it, install the newer `dovy.vsix` the same way.

## Android Studio and IntelliJ IDEA

Download `dovy-intellij.zip` and leave it zipped. In the IDE open **Settings** (**Preferences** on older macOS versions), then **Plugins**, choose the gear icon, then **Install Plugin from Disk...**, pick the zip and restart the IDE when asked.

Then **Settings > Languages & Frameworks > Dovy** sets the paths to `dovy` and `lldb-dap`; left empty, the plugin looks on the `PATH`, then in `~/.dovy/bin` and `~/.cargo/bin`. The plugin colours Dovy code from the same grammar as VS Code, runs `dovy lsp` through the IDE's language server client, adds run configurations for `dovy run`, `build`, `test` and `check` from the gutter icons on `main` and on each `test`, links errors to their lines, and debugs a `run` configuration through `dovy dap`.

To update it, install the newer zip the same way; the IDE replaces the old version.

## Building them yourself

Each file of a release can be built from a checkout of the repository, as [editors/README.md](https://github.com/nassimus26/dovy/blob/main/editors/README.md) describes:

```sh
cargo build --release -p dovy_cli                      # target/release/dovy
cd editors/vscode && npm ci && npm run package         # dovy.vsix
cd editors/intellij && ./gradlew buildPlugin           # build/distributions/dovy-intellij-0.1.0.zip
```

The release workflow, `.github/workflows/release.yml`, builds the `dovy` binaries and the VS Code extension when a release is published; the IntelliJ plugin is built against an installed Android Studio and attached with `editors/release-intellij.sh`.
