# Overview

Dovy-UI is the `ui` package: one declarative toolkit that lays out and draws the same interface, pixel for pixel, on macOS, Windows, Linux, the web, iOS and Android, and adapts it to every screen, from a phone held upright to a desktop window on a wide monitor.

> **Being built.** The core of Dovy-UI runs headless today: components, state, layout, focus, finding and acting on elements, and component tests ([Status](status.md)). Windows, drawing and the GPU come next. Examples on this page that use parts not built yet are marked in [Status](status.md).

## The principles

| Principle | What it means for your code |
|---|---|
| One toolkit, one look | An interface is written once and drawn the same on every platform, on Dovy-UI's own GPU renderer; no per-platform widget differences leak in |
| Native where the platform is the product | Text input methods, clipboard, drag and drop, file dialogs, notifications, the macOS menu bar, `Cmd` or `Ctrl` shortcuts, scrolling physics, accessibility and system settings (dark mode, contrast, reduced motion, text size) are the system's own |
| Responsive by construction | Layout works from the space a component is given, not from the screen it runs on |
| Fine-grained reactivity | A change redraws only what reads the changed state; there is no virtual tree diffed on every change |
| Compiled ahead of time | Components are ordinary Dovy functions, compiled like any other code; development builds reload changed functions into the running program |
| Simple to master | Three ideas carry an application: `@View` functions, state and modifiers. Focus follows the source order, any element on screen, from any package, can be found and changed in one line, and nothing needs disposing ([Coming from Flutter](coming-from-flutter.md)) |
| Accessible by default | Every component carries a role, label, value, state and actions, exposed to each platform's accessibility interface; a component without a label is a lint warning |

## A first look

```kotlin dovy preview
import dovy.ui.*

@View
fun Counter(start: Int = 0) {
    let count = state(start)
    Row(gap = 8.dp, align = Align.Center) {
        Button("−", enabled = count.value > 0) { count.value -= 1 }
        Text("${count.value}", style = Type.title)
        Button("+") { count.value += 1 }
    }
}

fun main() = ui.run(Window("Counter") { Counter() })
```

## What it builds on

- **Fibers and structured concurrency.** Components run on one fiber pinned to the UI thread; work started by a component is a fiber cancelled when the component goes away, and the compiler's shareability checks make a race with the interface a compile error.
- **The GPU layer of Dovy-AI.** The renderer shares its GPU access with `@Kernel`, so a chart or an image filter written as a kernel draws straight into the interface.
- **The standard library's text.** Unicode segmentation, bidirectional text and locales come from the `text` and `i18n` packages.

## Competes with

Flutter, Compose Multiplatform and SwiftUI. The targets: 120 frames a second while scrolling a long list on a mid-range phone, a first frame within 100 ms on the desktop, a desktop application under 15 MB, and on the web the runtime and toolkit under 1.5 MB compressed.


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
