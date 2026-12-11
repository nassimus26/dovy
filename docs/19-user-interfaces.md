# User interfaces: Dovy-UI

> **Under development.** Dovy-UI is specified ([chapter 30](../spec/30-user-interfaces.md)) and is built in Phase 8 of the roadmap: the desktop and the web first, then iOS and Android. The examples on this page show the toolkit as it is designed; they do not compile yet.

Dovy-UI is the `ui` package: one toolkit for macOS, Windows, Linux, the web, iOS and Android. It lays out and draws the interface itself on the GPU (Metal, Direct3D 12, Vulkan, WebGPU), so an application looks and behaves the same everywhere, while what users expect from their system stays native: text input, the clipboard, menus, accessibility, dark mode and text size. The [Dovy-UI tutorial](../tutorials/14-user-interfaces.md) walks through a first application.

## Components and state

A component is a function marked `@View`. `state(start)` keeps a value at its place in the interface, and changing it redraws only what reads it: there is no virtual tree to compare.

```kotlin dovy preview
import ui.*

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

## Layout on every device

`Row`, `Column`, `Stack`, `Grid`, `Flow`, `Scroll` and `Split` lay components out. Lengths are in `dp`, independent of the screen's density, and text sizes in `sp`, which follow the user's setting. `Adaptive` chooses a layout by the space a component is given: `Compact` (under 600 dp), `Medium` (600 to 840) or `Expanded`. The standard components adapt by themselves: navigation becomes a bottom bar, a rail or a drawer, dialogs become sheets on narrow screens, touch targets grow under touch, and right-to-left languages mirror the layout.

## Building for each device

| Device | Target | Drawing |
|---|---|---|
| macOS, Windows, Linux | the native targets | Metal, Direct3D 12, Vulkan |
| The web | `--target wasm32-web` | WebGPU in a canvas, with an HTML layer for screen readers and search engines |
| iOS | the iOS application target | Metal |
| Android | the Gradle plugin | Vulkan |

## Concurrency and tools

Components run on the platform's UI thread; other fibers load data and change what the interface shows through a `shared class` model or a channel, so a race with the interface is a compile error. `task { }` in a component starts a fiber that is cancelled when the component leaves the screen. Live reload keeps the application's state, `@Preview` shows a component at several sizes and themes in the IDE, and `ui.test` drives components headlessly in `dovy test`, with golden images and accessibility checks.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
