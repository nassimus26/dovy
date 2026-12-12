# User interfaces with Dovy-UI

**Level 14 · Advanced.** One interface for macOS, Windows, Linux, iOS, Android and the web, adapting from a phone to a wide desktop window.

> **Under development.** Dovy-UI is specified ([chapter 30](../spec/30-user-interfaces.md)) and scheduled for Phase 10 of the roadmap: the desktop and the web first, then iOS and Android. The examples on this page show the toolkit as it is designed; they do not compile yet. The page will become a series of tutorials, one per kind of device, as the toolkit lands.

Dovy-UI is the `ui` package. It lays out and draws the interface itself, on the GPU (Metal, Direct3D 12, Vulkan, WebGPU), so an application looks and behaves the same everywhere, while what users expect from their system stays native: text input, the clipboard, menus, accessibility, dark mode and text size.

## A component

A component is a function marked `@View`. It describes what to show, and Dovy-UI calls it again when the state it read changes.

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

- `state(start)` keeps a value at this place in the interface; changing `count.value` redraws only what reads it. There is no virtual tree to diff.
- `Row`, `Column`, `Stack`, `Grid`, `Flow`, `Scroll` and `Split` lay components out, much as flexbox and CSS grid do.
- Lengths are in `dp`, independent of the screen's density, and text sizes in `sp`, which follow the user's text size setting.

## Every device: responsive layout

A layout adapts to the space its component is given, not to the screen, so the same component works full-screen on a phone, in a side panel or in a split view. `Adaptive` chooses a layout by size class: `Compact` (under 600 dp), `Medium` (600 to 840) or `Expanded`.

```kotlin dovy preview
@View
fun Mail(model: Inbox) = Adaptive { size ->
    match size.width {
        SizeClass.Compact  -> Stack { MessageList(model) }        // phone: one pane
        SizeClass.Medium   -> Row {                               // tablet: a navigation rail
            NavRail()
            MessageList(model)
        }
        SizeClass.Expanded -> Row {                               // desktop: three panes
            NavDrawer()
            MessageList(model)
            Reader(model)
        }
    }
}
```

The standard components adapt by themselves too: navigation shows as a bottom bar, a rail or a drawer; dialogs become full-screen sheets on narrow screens; touch targets grow to 48 dp under touch; right-to-left languages mirror the layout.

## Building for each device

| Device | Target | How it draws |
|---|---|---|
| macOS, Windows, Linux | the native targets (`dovy build`) | Metal, Direct3D 12, Vulkan |
| The web | `dovy build --target wasm32-web` | WebGPU in a canvas, with a hidden HTML layer for screen readers, find and text input; `--prerender` writes the first frame as HTML for search engines |
| iOS | the iOS application target | Metal |
| Android | the Gradle plugin, from Android Studio | Vulkan |

## Work in the background

Components run on the platform's UI thread. Other fibers load and save data and change what the interface shows through a `shared class` model or a channel, and the compiler's shareability checks make a race with the interface a compile error. `task { }` inside a component starts a fiber that is cancelled when the component leaves the screen, so a closed screen stops what it started.

## Tools

Live reload swaps changed components into the running application and keeps its state; `@Preview` shows a component in the IDE at several sizes, themes and text sizes side by side; and `ui.test` drives components headlessly in `dovy test`, with golden images that are the same pixels on every platform and accessibility checks on labels, contrast and target sizes.

Previous: [Artificial intelligence](13-artificial-intelligence.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
