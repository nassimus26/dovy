# Checking Dovy-UI on real devices

What no test on Linux, in a simulator or under Wine can show. Each command prints what it checked and ends with the line given; a step that needs a person says what to do and what to see.

## A Mac

From the repository, with Xcode's command line tools and `dovy` on the `PATH`. The terminal needs **System Settings > Privacy & Security > Accessibility**, and the pointer moves by itself for about a minute.

| Command | Checks | Ends with |
|---|---|---|
| `products/ui/shell-macos/hand-check.sh input` | A real click and real keys, accents included, reach the window | `input: ok` |
| `products/ui/shell-macos/hand-check.sh voiceover` | Another process reads the elements as VoiceOver does and presses the button; VoiceOver says "Press me, button" when AppleScript may control it (VoiceOver Utility > General) | `voiceover: ok` |
| `products/ui/shell-macos/hand-check.sh drag` | An element's text and its file are dropped in another program's window | `drag: ok` |
| `products/ui/shell-macos/hand-check.sh notch` | On a Mac with a notch, the program's window goes in full screen and its content starts under the notch, wherever macOS puts the window; needs no Accessibility permission. Passed on a MacBook Pro on 31 December 2026 | `notch: ok`, after `the notch takes 32` (or that screen's height) |

`products/ui/shell-macos/hand-check.sh` with no argument runs the four and ends with `hand-check.sh: ok`.

## An iPhone or iPad

On a Mac with Xcode and an Apple developer account, the phone connected, trusted, with **Developer Mode** on.

| Step | Command or action | Expected |
|---|---|---|
| 1 | `products/ui/shell-ios/device.sh run -t TEAM_ID -p dev.mobileprovision` | `dovy-ui-test: passed`, then `device.sh: ok`: Metal's frame within two levels of the reference, a tap, typing, composition, VoiceOver's elements, gestures, the background and back |
| 2 | Turn the phone on its side and back | The content keeps clear of the notch and the home indicator; nothing is cut |
| 3 | Tap the field, type an accent by holding a key, then a word with the Japanese or Chinese keyboard | The keyboard does not hide the field; the composed text shows underlined, then stays |
| 4 | Turn VoiceOver on (triple click) and swipe through the window | Each element is said once, in reading order, with its role; a double tap acts |
| 5 | Scroll a list on a 120 Hz phone with Instruments' Core Animation template | 120 frames a second, the 99th percentile frame under 8.3 ms |
| 6 | `ASC_KEY_ID=... ASC_ISSUER_ID=... products/ui/shell-ios/device.sh store -t TEAM_ID -p store.mobileprovision -c icon.png` | `device.sh: ok` after Apple's validation; with `-u`, the build appears in TestFlight |

## An Android phone

On any machine with the Android SDK, an NDK and a JDK, the phone connected with **USB debugging** on.

| Step | Command or action | Expected |
|---|---|---|
| 1 | `products/ui/shell-android/apk.sh -a arm64-v8a -r` | `Built .../main.apk (arm64-v8a)` |
| 2 | `products/ui/shell-android/emulator-check.sh` (it takes a phone as well) | `dovy-ui-test: renderer vulkan` and `dovy-ui-test: passed` |
| 3 | `DOVY_UI_RENDERER=cpu products/ui/shell-android/emulator-check.sh` | `renderer cpu` and `passed` |
| 4 | Turn the phone, open the keyboard on the field, type a word the keyboard corrects | The content keeps clear of the cutout and the keyboard; the correction replaces the word |
| 5 | Turn TalkBack on and swipe through the window | Each element is said once, in reading order; a double tap acts |
| 6 | Scroll a list while `adb shell dumpsys SurfaceFlinger --latency` runs | The display's refresh rate, the 99th percentile frame inside its budget |
| 7 | `DOVY_ANDROID_STORE_PASS=... products/ui/shell-android/store.sh -k upload.jks` | `store.sh: .../app-release.aab, signed with upload`; Play Console takes it in internal testing |

## Windows

On Windows 10 or later with a GPU, Rust, and Visual Studio's C++ tools, from the repository.

| Step | Command or action | Expected |
|---|---|---|
| 1 | `cargo build --release -p dovy_cli`, then in `products/ui/shell-windows`: `..\..\target\release\dovy test` | No failure, and no line that says `no DXGI swapchain`: Direct3D 12 draws the embedded window itself |
| 2 | `cargo test --release -p dovy_cli --test hot_reload` | `a_changed_function_is_loaded_into_the_running_program ... ok`, linked by Microsoft's linker |
| 3 | Drag an element that carries a file to Explorer, one that carries text to WordPad, and text from a browser onto a drop target | The file is copied, the text appears where the pointer was, the target takes the text |
