# Lane 9: Dovy-UI, what is done and what is left

Started from `main` at 3ac64c8beef8b5b478e6f50c1d5a1cd659d27998, on the branch `lane9-ui-finish`. Not merged, not deployed.

**Dovy-UI goes from 96% to 98%.** Everything that could be built and tested on this Linux machine from the list of the roadmap is done. What stands between 98% and 100% is two pieces of the renderer that nobody has built yet, a small memory limit, and checks that need a Mac, a Windows PC, an iPhone, an Android phone and an Apple developer account (last section).

| Row | Before | After | Still needs |
|---|---|---|---|
| Components | 100% | 100% | |
| Responsive layout | 98% | 98% | a Mac with a notch |
| Renderer | 99% | 99% | code: complex scripts, a compositor thread |
| Desktop shells | 92% | 97% | a Mac; a Windows PC with a GPU |
| Web | 92% | 100% | |
| Themes, tools, targets | 97% | 99% | a Windows PC with Visual Studio; a Linux PC with a GPU; 9 bytes an element |
| Mobile | 95% | 95% | an Apple account, an iPhone, an Android phone and SDK |

## 1. Responsive layout: 98%

- **Left**: the safe area beside a notch, seen on such a screen.
- **Done**: a test with a simulated safe area that comes with full screen and goes with it: layout, clicks, a dialog and the drawn pixels (`ui/core/src/device_test.dovy`); the script for the Mac, `ui/shell-macos/hand-check.sh notch`.
- **To finish**: on a Mac with a notch, `ui/shell-macos/hand-check.sh notch`. Expected: `the notch takes 32` (or that screen's height), then `notch: ok`.

## 2. Renderer: 99%

- **Left**: the row did not say. What was missing: (a) a frame with more different glyphs than the atlas holds was drawn with wrong letters on every GPU; (b) scripts whose letters change places (Devanagari and the other Indic scripts, Khmer, Myanmar) are drawn in typed order; (c) scrolling and animation stop while the program's own code is busy, since no thread composes the layers alone.
- **Done**: (a), with tests on the shared front end and on Vulkan against the reference rasterizer. No golden image changed.
- **Not done**: (b) and (c). They need no hardware: they are work left, each a piece of its own, and are now named in the row. (b) needs a shaper with the Indic, Khmer and Myanmar reordering rules and fonts to test it.

## 3. Desktop shells: 92% to 97%

- **Dragging out on Linux**: XDND as the source on X11, the data device on Wayland, text and files, refusals, a drag given up, and 200 KB of text through a pipe while the window goes on. 34 tests of `ui/shell-linux` pass in dev and release under Xvfb and sway. A GTK 3 program took the text and the files.
- **Windows, under Wine**: drags out and in through OLE; a Dovy-UI window inside another program's window, clicked and typed in; another program's window over an element. 15 tests pass in dev and release. A C program of its own process took the drags.
- **Repaired on the way**: the Windows shell's fiber could move to another thread, which lost messages or hung; it is now pinned.
- **Also repaired**: opening a second window beside one drawn by Direct3D 12 hung under Wine in about one run of four on a busy machine (a deadlock between Wine's OpenGL start-up and Mesa). The windows of a program now share one device; 20 runs of 20 pass.
- **What Wine cannot show**: an embedded window drawn by Direct3D 12 (Wine gives a child window no swapchain, so its frames are read back), and Explorer, Office or a browser as the other side of a drag.
- **To finish**:
  - on a Mac, `ui/shell-macos/hand-check.sh input voiceover drag`. Expected: `input: ok`, `voiceover: ok`, `drag: ok`, `hand-check.sh: ok`. Its Swift helper, `hand/hand.swift`, was **never compiled** (no Swift here): a compile error on the first run is possible. Its test window was run on Linux.
  - on Windows, the table "Windows" of `ui/CHECK-ON-DEVICES.md`, steps 1 and 3.

## 4. Web: 92% to 100%

- **Firefox** 162 runs the tests Chromium runs, on the CPU pixels, WebGL 2 and WebGPU: 18 of 18 in `ui/shell-web` in dev and release, 4 of 4 in `crates/dovy_cli/tests/web.rs`.
- **Repaired**: Firefox's process died on a WebGPU canvas of a format other than its preferred one; the page now asks for the preferred format.
- **Notes**: Playwright's and Mozilla's download servers are closed to this machine, so Firefox came from conda-forge and is driven through WebDriver BiDi, not through Playwright's own build. The part of `web.rs` for handlers that wait runs in Firefox; under Node 22, which has no JSPI, it is left out.

## 5. Themes, components, tools and targets: 97% to 99%

**Memory.** The toolkit's addition over a bare window, the limit being 8 MB:

| | Before | After |
|---|---|---|
| Addition over a bare X11 window | 11.4 MB | 7.4 MB (7.4 to 7.9 from run to run) |
| First frame | 31 ms | 31 ms |
| Scrolling, median and 99th percentile frame | 5.5 and 7.5 to 9 ms | the same |

The last two rows compare the two builds side by side. The savings: functions laid out in the order they call each other, trace tables that need no relocation and are read only when a stack is walked, frames sent to the X server in strips, the input method opened at the first text field. Both compilers changed, with the same output (`selfhost_llvm`).

All targets, measured on the finished branch by `ui/targets/run.py` (`ui/targets/results/2026-12-31-linux-x64.md`): 13 of 15 met. The application of moderate size had grown past its 15 MB; it is at 14.1 MB again, since Rust's own debug information and an index debuggers do not need are no longer linked into programs. The two not met:

- the addition with Vulkan, 50 MB against 8, on a software device; it needs a machine with a GPU to be measured fairly;
- a row of a text and a button, 192 bytes an element as measured, 169 of them heap, against 160. It was the same on `main` (heap 168 to 171). The records are in `ui/core`, which `lane7-ui` is rewriting, so I left them alone.

A screen opened 1,000 times ends 0.92% to 1.06% above its start, against 1%, so a run can miss it. What grows is the runtime's flight recorder filling its fixed ring; with the recorder off it is 0.2%. The growth is the same as on `main`; the start is smaller.

**Live reload for MSVC-linked programs.** A program linked with `lld-link` against Microsoft's libraries takes patches while it runs (`hot_reload.rs`, 3 of 3, under Wine; a real window too). Microsoft's libraries are not in the repository and CI does not have them, so there that test is left out.

- **To finish**: on Windows with Visual Studio, `cargo test --release -p dovy_cli --test hot_reload`. Expected: `a_changed_function_is_loaded_into_the_running_program ... ok`.

## 6. Mobile: 95%

- **Prepared, not run for real**: `ui/shell-ios/device.sh` (signs, installs, checks; packs for the App Store), `ui/shell-android/store.sh` (the signed release .aab through the Gradle plugin). Both stop with a clear message when a parameter is missing. Tested with stand-ins for Apple's and Android's tools (`crates/dovy_cli/tests/ui_store.rs`, 3 of 3): this shows what the scripts ask of the tools, not that Apple or Google take the result.
- **Why no .aab was built here**: Google's download server is closed to this machine, so no Android SDK or NDK; and no `/dev/kvm`, so no emulator.
- **To finish**: the sections "An iPhone or iPad" and "An Android phone" of `ui/CHECK-ON-DEVICES.md`:
  - `ui/shell-ios/device.sh run -t TEAM_ID -p dev.mobileprovision`: `dovy-ui-test: passed`, `device.sh: ok`
  - `ASC_KEY_ID=... ASC_ISSUER_ID=... ui/shell-ios/device.sh store -t TEAM_ID -p store.mobileprovision -c icon.png`: `device.sh: ok`
  - `ui/shell-android/apk.sh -a arm64-v8a -r`, then `ui/shell-android/emulator-check.sh` with the phone connected: `dovy-ui-test: passed`
  - `DOVY_ANDROID_STORE_PASS=... ui/shell-android/store.sh -k upload.jks`: `store.sh: .../app-release.aab, signed with upload`

## Tests

All on this machine, on the finished code unless said otherwise. No golden image changed.

| What | Result |
|---|---|
| `ui/core` | 248 of 248 in release; 247 in dev, then the notch test by itself |
| `ui/vulkan` (lavapipe) | 15 of 15 in dev and release |
| `ui/metal`, its part that runs on Linux | 10 of 10 in dev |
| `ui/shell-linux` (Xvfb and sway) | 34 of 34 in dev and release |
| `ui/shell-web` (Chromium and Firefox) | 18 of 18 in dev and release |
| `ui/d3d12` (Wine) | 11 of 11 in dev and release |
| `ui/shell-windows` (Wine) | 15 of 15 in dev and release |
| `selfhost_llvm`, the two compilers' output compared | 3 of 3 |
| `hot_reload`, `size`, `debugger`, `walk`, `stack_overflow`, `web`, `ui_store`, `tutorials` | pass |
| `cross`, `java`, `pgo`, `explain`, `selfhost_cross`, `build`, `wasi`, `emitted`, `spread`, `sbom`, `selfhost_unit` | pass; run before the last change to the debug information |
| `conformance`, shard 0 of 6 | dev and release builds pass; the mixed builds (LLVM and Cranelift in one program) **did not finish**: stopped with the lane, in the programs beginning with r, with no result reported |
| `monitor` | fails when its tests run at once; 3 of 3 one at a time |

`cargo fmt --check` is clean; clippy gives one warning, left as it is: `result_large_err` on `program_data` in `crates/dovy_codegen_cranelift/src/lib.rs`, whose error should be the crate's own `Error`.

**Not run or not finished**: the mixed builds of shard 0, the other five shards of the conformance suite; anything on a Mac, a phone or Windows itself.

CI has a new job, `ui`, that runs these on Linux. **It has not run on GitHub yet** (no workflow was started).

## What stands between 98% and 100%

1. A Mac, one with a notch for the last part: `ui/shell-macos/hand-check.sh` (about 5 minutes, hands off).
2. A Windows PC with a GPU and Visual Studio: three steps of `ui/CHECK-ON-DEVICES.md`.
3. A Linux PC with a GPU: `python3 ui/targets/run.py`. Expected: "addition over a bare Vulkan window" under 8 MB.
4. An Apple developer account, an iPhone, an Android phone and a machine with the Android SDK: the rest of that file.
5. Code: complex scripts and a thread that composes the layers, in the renderer; and 9 bytes less an element.

When 1 to 4 pass, the figure is about 99.8%; the code of 5 brings 100%.
