# Tools and plugins

Install the `dovy` command with [a package manager](#install-the-dovy-command), or download it and the editor plugins from the [latest GitHub Release](https://github.com/nassimus26/dovy/releases/latest): the `dovy` binary for macOS, Linux and Windows, the extension for VS Code, and the plugin for Android Studio and IntelliJ IDEA. The plugins are clients of `dovy`: `dovy lsp` answers everything about the code and `dovy dap` debugs it, so install `dovy` first. The latest release is [0.5.7](https://github.com/nassimus26/dovy/releases/latest), and every link below downloads the latest one, except the two editor plugins, whose latest version is 0.5.7. Every release is built from a tag on GitHub by the release workflow, and `SHA256SUMS` lists the checksum of each file.

## Downloads

| What | File | For |
|---|---|---|
| `dovy` for macOS on Apple silicon | [dovy-macos-arm64.tar.gz](https://dovy.cc/download.php?f=dovy-macos-arm64.tar.gz) | macOS 13 or newer, M1 and later |
| `dovy` for macOS on Intel | [dovy-macos-x64.tar.gz](https://dovy.cc/download.php?f=dovy-macos-x64.tar.gz) | macOS 13 or newer |
| `dovy` for Linux x86-64 | [dovy-linux-x64.tar.gz](https://dovy.cc/download.php?f=dovy-linux-x64.tar.gz) | glibc 2.35 or newer |
| `dovy` for Linux on Arm | [dovy-linux-arm64.tar.gz](https://dovy.cc/download.php?f=dovy-linux-arm64.tar.gz) | glibc 2.35 or newer |
| `dovy` for Windows x86-64 | [dovy-windows-x64.zip](https://dovy.cc/download.php?f=dovy-windows-x64.zip) | Windows 10 or newer |
| `dovy` for Windows on Arm | [dovy-windows-arm64.zip](https://dovy.cc/download.php?f=dovy-windows-arm64.zip) | Windows 11 |
| VS Code extension | [dovy.vsix](https://dovy.cc/download.php?f=dovy.vsix&v=v0.5.7) | VS Code 1.91 or newer, and editors that install VSIX files |
| Android Studio and IntelliJ IDEA plugin | [dovy-intellij.zip](https://dovy.cc/download.php?f=dovy-intellij.zip&v=v0.5.7) | Android Studio 2026.1 and IntelliJ IDEA 2026.1 (build 261) or newer |
| `dovy` for Debian and Ubuntu, Fedora and RHEL | `dovy_VERSION_amd64.deb`, `dovy_VERSION_arm64.deb`, `dovy-VERSION-1.x86_64.rpm`, `dovy-VERSION-1.aarch64.rpm` on the [release page](https://github.com/nassimus26/dovy/releases/latest) | glibc 2.35 or newer; prefer the [repositories](#debian-and-ubuntu-apt), which update |
| Checksums | [SHA256SUMS](https://github.com/nassimus26/dovy/releases/latest/download/SHA256SUMS) | `shasum -a 256 -c SHA256SUMS --ignore-missing` |

Older versions, and the notes of each release, are on the [releases page](https://github.com/nassimus26/dovy/releases). The VS Code extension is also on the [VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=nmoualek.dovy) and on [Open VSX](https://open-vsx.org/extension/nmoualek/dovy), as `nmoualek.dovy`. The plugin for Android Studio and IntelliJ IDEA is not on the JetBrains Marketplace yet: install it from its file, as below.

## Install the dovy command

Releases are 0.x versions and every channel below serves the same binaries, those attached to the [latest GitHub Release](https://github.com/nassimus26/dovy/releases/latest), and updates itself when a new release is published.

| Way | Supported systems | Command |
|---|---|---|
| Homebrew | macOS 13+ (Apple silicon, Intel), Linux (x86-64, Arm) | `brew install nassimus26/dovy/dovy` |
| Install script | macOS, Linux | `curl -fsSL https://dovy.cc/install.sh \| sh` |
| apt | Debian 12+, Ubuntu 22.04+ (x86-64, Arm) | `curl -fsSL https://dovy.cc/apt.sh \| sudo sh` then `sudo apt install dovy` |
| dnf | Fedora 36+, RHEL 10+ (x86-64, Arm) | [below](#fedora-and-rhel-dnf) |
| PowerShell script | Windows 10+ (x64, Arm64) | `irm https://dovy.cc/install.ps1 \| iex` |
| Scoop | Windows 10+ (x64, Arm64) | `scoop bucket add dovy https://github.com/nassimus26/dovy-packages` then `scoop install dovy` |
| winget | Windows 10+ (x64, Arm64) | `winget install NassimMoualek.Dovy`; Microsoft adds each version after a review, so it can be older than the latest release |
| Nix | Linux (x86-64, Arm), macOS (Apple silicon, Intel) | `nix profile install github:nassimus26/dovy-packages` |
| Containers | Docker, Podman, Kubernetes (linux/amd64, linux/arm64) | `docker run --rm -v "$PWD":/work ghcr.io/nassimus26/dovy run`; on Quay.io and Docker Hub too ([Container images](25-container-images.md)) |
| By hand | every system | the archives in the [table above](#downloads) |

The Linux packages and binaries need glibc 2.35 or newer: Ubuntu 22.04, Debian 12, Fedora 36, RHEL 10 and later. Alpine and other musl systems take `dovy-linux-x64-musl.tar.gz` or `dovy-linux-arm64-musl.tar.gz` (from 0.3.0), a static `dovy` whose programs are static too, or the `dovy:alpine` image.

### Homebrew

```sh
brew install nassimus26/dovy/dovy
brew upgrade dovy                    # later, to update
```

The formula lives in the tap [nassimus26/homebrew-dovy](https://github.com/nassimus26/homebrew-dovy). It installs the release's binary, checked against its SHA-256, and its `brew test` creates and runs a project. Dovy is not in Homebrew's main repository yet (so not `brew install dovy`): Homebrew accepts a project there once it is older than 30 days and well known.

### Install script

```sh
curl -fsSL https://dovy.cc/install.sh | sh
curl -fsSL https://dovy.cc/install.sh | sh -s -- --modify-path        # also add ~/.dovy/bin to the PATH in your shell profile
curl -fsSL https://dovy.cc/install.sh | sh -s -- --version v0.5.7     # a given release
```

The script downloads the archive for your system and processor, checks it against the release's `SHA256SUMS`, and puts `dovy` in `~/.dovy/bin` (`--dir` or `DOVY_INSTALL_DIR` to choose another folder). It writes nothing else unless `--modify-path` is given. Run it again to update. Read it first at [dovy.cc/install.sh](https://dovy.cc/install.sh) if you prefer.

### Debian and Ubuntu (apt)

```sh
curl -fsSL https://dovy.cc/apt.sh | sudo sh
sudo apt install dovy
```

[apt.sh](https://dovy.cc/apt.sh) adds the signing key (after checking its fingerprint) and the repository, then runs `apt-get update`; it installs nothing else. The same by hand:

```sh
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://nassimus26.github.io/dovy-packages/dovy.gpg | sudo tee /etc/apt/keyrings/dovy.gpg >/dev/null
curl -fsSL https://nassimus26.github.io/dovy-packages/apt/dovy.sources | sudo tee /etc/apt/sources.list.d/dovy.sources >/dev/null
sudo apt update && sudo apt install dovy
```

`sudo apt upgrade` then picks up new releases. The repository is signed with the key `084C 8F6E 0AFD 84AE 9CBA  90A1 7DEF E47F 4191 7DD5`, which apt trusts for this repository only (`Signed-By`). The `.deb` files are also attached to each release: `sudo apt install ./dovy_0.5.7_amd64.deb`.

### Fedora and RHEL (dnf)

```sh
sudo curl -fsSL -o /etc/yum.repos.d/dovy.repo https://nassimus26.github.io/dovy-packages/rpm/dovy.repo
sudo dnf install dovy
```

dnf asks once to import the signing key. Check its fingerprint before you accept: `084C 8F6E 0AFD 84AE 9CBA  90A1 7DEF E47F 4191 7DD5` (Nassim MOUALEK, Dovy package signing). The `.rpm` files are also attached to each release.

### Windows

In PowerShell:

```powershell
irm https://dovy.cc/install.ps1 | iex
```

The script downloads the archive for your processor (x64 or Arm64), checks it against the release's `SHA256SUMS`, puts `dovy.exe` in `%USERPROFILE%\.dovy\bin` and adds that folder to your user `Path`. Run it again to update. `DOVY_VERSION=v0.5.7` installs a given release, `DOVY_INSTALL_DIR` another folder, and `DOVY_NO_MODIFY_PATH=1` leaves the `Path` alone.

With [Scoop](https://scoop.sh):

```powershell
scoop bucket add dovy https://github.com/nassimus26/dovy-packages
scoop install dovy
```

`scoop update dovy` updates it. With winget: `winget install NassimMoualek.Dovy`. Each version reaches winget once Microsoft's [winget-pkgs](https://github.com/microsoft/winget-pkgs) repository has reviewed it, so check `dovy --version`: Scoop and the script above always give the latest release.

### Nix

```sh
nix profile install github:nassimus26/dovy-packages
nix run github:nassimus26/dovy-packages -- --version     # without installing
```

The flake in [nassimus26/dovy-packages](https://github.com/nassimus26/dovy-packages) installs the release's binary, checked against its SHA-256; on Linux it is patched for the Nix store and finds the C compiler it links programs with. `nix profile upgrade` picks up new releases. It needs flakes enabled (`experimental-features = nix-command flakes`).

### Container images

**Every build of Dovy and of its products runs on the smallest Linux image**: `dovy`, Dovy-DB, Dovy-Cache, Dovy-Broker and the programs you build are static on musl, so they run on Alpine or on an empty image. The images `dovy`, `dovy:alpine`, `dovy-db`, `dovy-cache` and `dovy-broker`, for amd64 and arm64 on ghcr.io, Quay.io and Docker Hub, have their own page: [Container images](25-container-images.md).

```sh
docker run --rm -v "$PWD":/work ghcr.io/nassimus26/dovy run
```

### By hand

Unpack the archive and put `dovy` on your `PATH`; `~/.dovy/bin` is a good place for it, and the IntelliJ plugin looks there even when it is not on the `PATH`:

```sh
mkdir -p ~/.dovy/bin
tar -xzf dovy-macos-arm64.tar.gz
mv dovy-macos-arm64/dovy ~/.dovy/bin/
export PATH="$HOME/.dovy/bin:$PATH"     # add this line to ~/.zshrc or ~/.bashrc
dovy --version
```

On macOS, a binary downloaded with a browser is quarantined until it is allowed: run `xattr -d com.apple.quarantine ~/.dovy/bin/dovy` once (Homebrew and the install script do not need this). On Windows, unzip `dovy.exe` into a folder such as `%USERPROFILE%\.dovy\bin` and add that folder to the `Path` in the environment variables.

### Requirements

`dovy` carries the standard library and the runtime. `dovy build` links native programs with your platform's C toolchain: Xcode's command line tools on macOS (`xcode-select --install`), `clang` or `gcc` on Linux, and the Visual Studio build tools or LLVM on Windows. Debugging needs LLVM's `lldb-dap`, which `dovy dap` finds through `DOVY_LLDB_DAP`, the `PATH`, or Xcode on macOS. Then follow [Getting started](01-getting-started.md).

## VS Code

[What the plugins do, in screenshots](https://dovy.cc/ide-plugins.html).

Search for `dovy` in the Extensions view and install the extension of `nmoualek`, or from a terminal:

```sh
code --install-extension nmoualek.dovy
```

VS Code then updates it with each release. To install it from the file instead, download `dovy.vsix`, open the Extensions view, choose the `...` menu at its top, then **Install from VSIX...**, and pick the file. From a terminal:

```sh
code --install-extension dovy.vsix
```

The extension runs the `dovy` on the `PATH`; the `dovy.path` setting names another one, such as `~/.dovy/bin/dovy`. **Dovy: Select Toolchain** (also a click on the Dovy version in the status bar) lists the toolchains as described in [Toolchains](#toolchains-download-a-version-of-dovy) and sets `dovy.path` to the one chosen: for the workspace when it sets `dovy.path` already, else for the user. It colours Dovy code, runs `dovy lsp` for errors, completion, navigation and formatting, debugs with F5 through `dovy dap` (no `launch.json` needed for a single file), and adds tasks to build, run, test and check each project with a `dovy.toml`. Its other settings are `dovy.server.enable`, `dovy.server.extraEnv` and `dovy.trace.server`.

An extension installed from the file is updated the same way, with the newer `dovy.vsix`.

## Android Studio and IntelliJ IDEA

Download `dovy-intellij.zip` and leave it zipped. In the IDE open **Settings** (**Preferences** on older macOS versions), then **Plugins**, choose the gear icon, then **Install Plugin from Disk...**, pick the zip and restart the IDE when asked. The plugin needs that restart: the Plugins page shows **Restart IDE** instead of enabling it on the spot, because the colouring and the language server of files already open only start with the IDE.

Then **Settings > Languages & Frameworks > Dovy** lists the toolchains: the downloaded ones, the `dovy` on the `PATH` (and `~/.dovy/bin`, `~/.cargo/bin`), local builds of the compiler (`target/release/dovy` in or above the project) and those added with **Add Local…**. **+** opens the **Download Dovy** dialog described in [Toolchains](#toolchains-download-a-version-of-dovy), **−** deletes a downloaded one, and two choices below say which toolchain the IDE uses ("Automatic" is the `dovy` on the `PATH`) and which one this project uses ("Same as the IDE" by default; kept on this machine only). **Tools > Download Dovy Toolchain…** and the notification shown when no `dovy` runs, or when it does not fit the project's `dovy.toml`, open the same dialog. The path to `lldb-dap` is set on the same page. The plugin colours Dovy code from the same grammar as VS Code, runs `dovy lsp` through the IDE's language server client, adds run configurations for `dovy run`, `build`, `test` and `check` from the gutter icons on `main` and on each `test`, links errors to their lines, and debugs a `run` configuration through `dovy dap`.

To update it, install the newer zip the same way; the IDE replaces the old version.

## Toolchains: download a version of Dovy

As IntelliJ IDEA and Android Studio download a JDK, the plugins and the `dovy` command list the releases of Dovy and download the one you choose:

| Where | How |
|---|---|
| Android Studio, IntelliJ IDEA | **Settings > Languages & Frameworks > Dovy**, **+**; **Tools > Download Dovy Toolchain…**; the toolchain notification |
| VS Code | **Dovy: Select Toolchain**, or the Dovy version in the status bar; the toolchain notification |
| The command line | `dovy toolchain list`, `dovy toolchain install [VERSION]`, `dovy toolchain use [VERSION]` |
| Android builds | `dovy { toolchain = "0.5.7" }` in the module's `build.gradle.kts` uses that downloaded version |

The list shows every release, newest first, with its version, date and size, where it is listed, whether it is downloaded already, and whether it fits the project's `[package] dovy` requirement (`dovy = "0.5"` in `dovy.toml`); pre-releases and nightly builds show when you ask for them (the eye button in VS Code, `--all` on the command line). The line that fits the project is chosen first. The chosen release downloads with its progress shown, is checked against its SHA-256 (the digest the source lists, or the release's `SHA256SUMS`), and is unpacked into `~/.dovy/toolchains/VERSION` (`$DOVY_HOME/toolchains`); a download that does not match is thrown away. The IDE, or only the project, then uses it.

All of them share that folder: a version downloaded by Android Studio is in VS Code's list and in `dovy toolchain list`, and deleting it in one deletes it for all. `dovy toolchain use VERSION` makes it the `dovy` in `~/.dovy/bin`, where the install scripts put it, so a plugin left on "Automatic" follows. `dovy toolchain remove VERSION` deletes one, and `dovy toolchain which VERSION` prints its path.

The releases come from two sources, read at once, so either one is enough:

- **GitHub**: the [releases](https://github.com/nassimus26/dovy/releases) of `nassimus26/dovy`.
- **dovy.cc**: [dovy.cc/releases/index.json](https://dovy.cc/releases/index.json), for networks that block GitHub. It lists every release with its archives, sizes and SHA-256, and dovy.cc serves the newest release's archives itself. It is written each time the site is published after a release (`tools/site/release_index.py`). `DOVY_RELEASES_MIRROR` names another index with the same layout, such as a copy inside a company network.

A release listed by both is one line, with the source shown as "GitHub + dovy.cc"; its download tries GitHub first, then dovy.cc.

### Annotations

Hovering `@Name` shows the annotation's declaration, with its parameters, and its documentation. Going to the definition opens the declaration, and renaming it changes every place that names it, the imports and `disabling(Name)` in tests included. When a file imports an annotation that has the name of a standard one, the editor follows the imported one and says that it takes the standard one's place.

On an annotation that writes code, a standard one such as `@Data` or your own, hovering shows that code first: the members, the nested types and the declarations it added. An annotation composed of others shows what its parts wrote. **Dovy: Show Generated Code** in VS Code opens everything written for the type at the cursor.

### Code that `dovy migrate` wrote

A file that `dovy migrate` translated starts with a comment saying so, and each part with its source map, `// ../app/shop.py:12-30`: the original file, from the project's directory, and the lines the part translates. In both editors, hovering the comment shows those lines, and going to its definition (Ctrl or Cmd and click) opens them. **Dovy: Show Original Source** in VS Code, and **Code > Show Original Source** or the gutter icon beside the comment in Android Studio and IntelliJ IDEA, open the original of the part at the cursor beside it, its lines selected. Other editors ask `dovy lsp` with the `dovy/originalSource` request.

## Building them yourself

Each file of a release can be built from a checkout of the repository, as [editors/README.md](https://github.com/nassimus26/dovy/blob/main/editors/README.md) describes:

```sh
cargo build --release -p dovy_cli                      # target/release/dovy
cd editors/vscode && npm ci && npm run package         # dovy.vsix
cd editors/intellij && ./gradlew buildPlugin           # build/distributions/dovy-intellij-VERSION.zip
```

The release workflow, `.github/workflows/release.yml`, builds the `dovy` binaries, the Linux packages (`tools/packaging`) and the VS Code extension when a release is published, then asks [the Homebrew tap](https://github.com/nassimus26/homebrew-dovy) and [the package repositories](https://github.com/nassimus26/dovy-packages) to publish it; the IntelliJ plugin is built against an installed Android Studio and attached with `editors/release-intellij.sh`.
