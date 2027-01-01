# Platforms

One interface, drawn the same everywhere, with what users expect from their system kept native on each.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../../spec/30-user-interfaces.md)) and not built yet. The examples on this page show the toolkit as it is designed; they do not compile yet.

| Platform | Window and input | Graphics | Accessibility | Stage |
|---|---|---|---|---|
| macOS | AppKit window, menu bar, input methods | Metal | NSAccessibility | First |
| Windows | Win32 window, TSF input | Direct3D 12 (Vulkan where asked) | UI Automation | First |
| Linux | Wayland, X11 as fallback; IBus and Fcitx input | Vulkan | AT-SPI | First |
| Web (`wasm32-web`) | A `<canvas>` with a hidden DOM layer | WebGPU, WebGL 2 fallback | ARIA through the DOM layer | First |
| iOS | UIKit view, safe areas, keyboard | Metal | UIAccessibility | Second |
| Android | `SurfaceView` in an activity, built by the Gradle plugin from Android Studio | Vulkan | Android accessibility | Second |

## Native where it matters

Text input methods, the clipboard, drag and drop, file and print dialogs, notifications, the macOS menu bar, keyboard shortcuts (`Cmd` on Apple systems, `Ctrl` elsewhere), scrolling physics, accessibility and system settings such as dark mode, contrast, reduced motion and text size are each platform's own.

## Embedding

Embedding goes both ways: a Dovy-UI view can sit inside a native application (an `NSView`, an `HWND` child, an Android `View`, an HTML element), and a native view, such as a map or a web view, can sit inside a Dovy-UI tree. It works today on X11 and Windows (between programs) and on macOS (within one process): `openWindow(parent = ...)` and `AppWindow.embedNative(view, id)`.

## Mobile applications

The iOS and Android application targets are built with the toolkit's mobile shells, in the second stage. Android apps build from Android Studio through the Gradle plugin, and the IDE plugins show `@Preview`s of components ([Testing and tools](testing-and-tools.md)).


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
