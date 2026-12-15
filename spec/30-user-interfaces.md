# 30. User interfaces: Dovy-UI

[Back to the index](../SPEC.md)

Dovy-UI is the `ui` package: one declarative toolkit that draws the same interface, pixel for pixel, on macOS, Windows, Linux, iOS, Android and the web, and adapts its layout to every screen size, from a phone held upright to a desktop window on a wide monitor. It is **Locked**. It is a product of the Dovy ecosystem, a step of Phase 5 of the [roadmap](roadmap.md), built in two stages (its web half with the WebAssembly targets of Phase 7): the desktop and the web first, then iOS and Android, which bring their application targets with them.

## 30.1 Principles

- **One toolkit, one look, every platform.** An interface is written once. Dovy-UI lays it out and draws it itself, on the GPU, so it looks and behaves the same everywhere; nothing is translated into each platform's own widgets, whose differences would leak into every application.
- **Native where the platform is the product.** What users expect from their system stays the system's: text input methods, the clipboard, drag and drop, file and print dialogs, notifications, the menu bar on macOS, keyboard shortcuts (`Cmd` on Apple systems, `Ctrl` elsewhere), scrolling physics, accessibility and system settings such as dark mode, contrast, reduced motion and text size.
- **Responsive by construction.** Layout works from the space a component is given, not from the screen it runs on, so a component adapts wherever it is placed ([30.4](#304-responsive-layout)).
- **Reactive state, fine-grained updates.** A change redraws only what reads the changed state. There is no virtual tree diffed on every change.
- **Ahead of time, no interpreter.** Components are ordinary Dovy functions compiled like any other code ([23.1](23-targets-and-execution.md#231-execution-model-no-virtual-machine)); styles and layouts are values. Development builds reload changed functions into the running program ([30.8](#308-tooling)).
- **Accessible by default.** Every component carries semantics (role, label, value, state, actions), exposed to each platform's accessibility interface. A component without a label for assistive technology is a lint warning.

## 30.2 Components and state

A component is a function marked `@View`. It describes what to show; Dovy-UI calls it again when the state it read changes.

```kotlin dovy
import ui.*

@View
fun Counter(start: Int = 0) {
    let count = state(start)                      // state owned by this place in the tree
    Row(gap = 8.dp, align = Align.Center) {
        Button("−", enabled = count.value > 0) { count.value -= 1 }
        Text("${count.value}", style = Type.title)
        Button("+") { count.value += 1 }
    }
}

fun main() = ui.run(Window("Counter") { Counter() })
```

- **State.** `state(v)` keeps a value, read and written through `.value`, at this place in the tree across calls. `derived { ... }` computes a value from other state and is recomputed only when they change. A `shared class` model, or a `Signal` from [28](28-collections-and-streams.md), can be observed by any number of components, so application state lives outside the tree and is shared with fibers that load or save it.
- **Effects.** `onAppear { }`, `onChange(of = x) { }` and `task { }` start work tied to the component's life; a `task` is a fiber cancelled when the component leaves the tree (structured concurrency, [11](11-concurrency.md)), so a screen that is closed stops what it started.
- **The UI thread.** Components and their state run on one fiber pinned to the platform's UI thread. Other fibers change what the interface shows through shareable models or channels; the compiler's shareability checks ([11.5](11-concurrency.md)) make a race with the interface a compile error.
- **Lists.** `LazyColumn`, `LazyRow` and `LazyGrid` build only the items on screen, keyed by an identity the program gives, so a list of a million rows scrolls as fast as one of ten.

## 30.3 Rendering

Dovy-UI owns the whole path from the tree to the pixels:

| Stage | What it does |
|---|---|
| Layout | Measures and places components in one pass with constraints in, sizes out (30.4); results are cached and recomputed only below a change |
| Display list | Each component records drawing commands (paths, text runs, images, shadows, clips, effects) into a list kept between frames |
| Rasterization | A GPU renderer turns the lists into pixels: Metal on Apple systems, Direct3D 12 on Windows, Vulkan on Linux and Android, WebGPU on the web with WebGL 2 where WebGPU is missing; a CPU rasterizer for headless runs and tests |
| Text | Shaping through HarfBuzz, bidirectional text and line breaking by the Unicode algorithms of the `text` package ([17.4](17-standard-library.md)), glyphs from system fonts with bundled fallbacks, cached in an atlas |
| Composition | Layers for scrolling, animation and video, composed on the GPU at the display's refresh rate, with frame pacing that keeps work off the frame's critical path |

The renderer shares its GPU layer with `@Kernel` and the `gpu` package ([14](14-numerics-and-ai.md)), so a chart or an image filter written as a kernel draws straight into the interface.

**Performance targets**, gated like the others of [chapter 27](27-performance.md): 120 frames a second while scrolling a long list on a mid-range phone; first frame within 100 ms of start on desktop; a native desktop application of moderate size under 15 MB; on the web, the runtime and toolkit under 1.5 MB compressed before the application's own code.

## 30.4 Responsive layout

Responsiveness is part of layout, not a separate mechanism:

- **Constraints.** A parent gives each child a minimum and maximum size; the child picks its size within them. `Row`, `Column`, `Stack`, `Grid` (with named areas, fractions and `auto` tracks), `Flow` (wrapping), `Scroll` and `Split` cover what flexbox and CSS grid do.
- **Size classes.** The width a component is given falls in a class, `Compact` (under 600 dp), `Medium` (600 to 840) or `Expanded` (840 and over), and likewise for height. `Adaptive { size -> ... }` chooses a layout by class:

```kotlin dovy
@View
fun Mail(model: Inbox) = Adaptive { size ->
    match size.width {
        SizeClass.Compact  -> Stack { MessageList(model) }       // one pane, bottom navigation
        SizeClass.Medium   -> Row {                              // navigation rail
            NavRail()
            MessageList(model)
        }
        SizeClass.Expanded -> Row {                              // three panes
            NavDrawer()
            MessageList(model)
            Reader(model)
        }
    }
}
```

- **Container queries, not screen queries.** `Adaptive` reads the space its own parent gives, so the same component lays itself out in a phone screen, in a side panel of a desktop window, or in a split view, without knowing which.
- **Units that follow the user.** Lengths are in density-independent `dp`, text in `sp`, which follows the system's text size; layouts are tested at 200% text size by `dovy test` (30.8).
- **Device facts as state.** Orientation, safe areas (notches, rounded corners, the keyboard), the pointer kind (touch, mouse, pen), hover, and the window's size are state, so a change re-lays out only what reads it. Touch targets grow to 48 dp under touch.
- **Adaptive components.** The standard components adapt by themselves: navigation shows as a bottom bar, a rail or a drawer; dialogs become full-screen sheets on compact widths; menus become bottom sheets under touch; tables become lists of cards.
- **Right-to-left** layouts mirror automatically from the locale ([17.6](17-standard-library.md)).

## 30.5 Styling and theming

- **Styles are values.** A `Theme` holds colors, type scale, shapes, spacing and motion as typed tokens; components read tokens, never raw values, so a theme change restyles an application at once. Light, dark and high-contrast variants follow the system setting unless the application chooses.
- **One design system by default**, Dovy-UI's own, the same on every platform. An application may supply its own theme, or a platform-flavored one (the `ui.theme.cupertino` and `ui.theme.material` packages), without changing its components.
- **Animation** is declared on state: `animate(value, spec)` interpolates a change with springs or curves, at the display's refresh rate, and respects reduced motion.

## 30.6 Platforms

| Platform | Window and input | Graphics | Accessibility |
|---|---|---|---|
| macOS | AppKit window, menu bar, input methods | Metal | NSAccessibility |
| Windows | Win32 window, TSF input | Direct3D 12 (Vulkan where asked) | UI Automation |
| Linux | Wayland, X11 as fallback; IBus and Fcitx input | Vulkan | AT-SPI |
| iOS | UIKit view, safe areas, keyboard | Metal | UIAccessibility |
| Android | `SurfaceView` in an activity, built by the Gradle plugin (18.5) | Vulkan | Android accessibility |
| Web (`wasm32-web`) | A `<canvas>` with a hidden DOM layer (30.7) | WebGPU, WebGL 2 fallback | ARIA through the DOM layer |

Embedding goes both ways: a Dovy-UI view can sit inside a native application (an `NSView`, an `HWND` child, an Android `View`, an HTML element), and a native view, such as a map or a web view, can sit inside a Dovy-UI tree.

## 30.7 The web

The web build is the `wasm32-web` target ([23](23-targets-and-execution.md)): the application compiles to WebAssembly and draws into a canvas with WebGPU, through the same renderer as every other platform. Because a canvas alone is invisible to assistive technology, to the browser's find and to text input, Dovy-UI keeps a **semantic DOM layer** over it: a tree of transparent, positioned HTML elements mirroring the semantics of what is on screen (roles, labels, links, headings), so screen readers, browser find, links that open in a new tab and keyboard navigation work; and real `<input>` and `<textarea>` elements under focused text fields, so input methods, autofill, spell checking and the mobile keyboard behave natively. Text in the semantic layer is selectable and copyable.

For pages that must be indexed by search engines or shown before the WebAssembly loads, `dovy build --target wasm32-web --prerender` runs the components at build time (or on the server, from the same code) and emits static HTML of the first frame, which the application takes over when it starts.

**Why WebAssembly with Dovy's own renderer, and not JavaScript and the DOM.** Three ways were weighed:

| Option | For | Against |
|---|---|---|
| Compile Dovy to JavaScript and render with DOM elements and CSS | Smallest download; native browser text, selection and accessibility | A second compiler backend with different semantics (64-bit integers, fibers, `Simd`); layout and text by the browser differ from the other platforms, so the same interface would not look or behave the same; performance depends on the browser's layout engine |
| WebAssembly, rendering through DOM elements from Dovy's layout | Native text and accessibility | Every frame crosses into JavaScript to move elements; DOM updates are slower than drawing for dense or animated interfaces; text measured by the browser still differs from the other platforms |
| **WebAssembly, Dovy's own GPU renderer, plus a semantic DOM layer** | The same code, layout, text and pixels as every other platform; the performance of native code and the GPU; one renderer to test | A larger first download (held under 1.5 MB by the target of 30.3); accessibility, find, input methods and indexing need the DOM layer and prerendering, which this design includes |

The third gives the one property the others cannot: the same interface on every platform, tested once. Its costs are paid by design (the semantic layer, prerendering and a size budget) rather than left to each application. The choice is recorded in [decisions](decisions.md).

## 30.8 Tooling

- **Live reload.** A development build reloads changed component functions into the running application, keeping state, through the per-function machine code reuse of `object(instance)` ([21.3](21-implementation.md)).
- **Previews.** A function marked `@Preview` renders in the IDE plugins (18.5) at chosen size classes, themes, text sizes and locales, side by side.
- **Tests.** `ui.test` drives components headlessly on the CPU rasterizer: find by semantics (`byRole`, `byLabel`), click, type, scroll and wait on the virtual clock; golden images compared per pixel with a tolerance, rendered identically on every platform; accessibility checks (labels, contrast, target sizes) and layouts at every size class and at 200% text size run with `dovy test`.
- **Inspector.** `dovy dap` shows the component tree, each component's state, layout bounds and redraw counts, and the frame timeline.

## 30.9 What it builds on

| Needs | From |
|---|---|
| `wasm32-web` and JavaScript interop | Phase 7 |
| iOS and Android application targets and the Gradle plugin | Built in Phase 5 with the toolkit's mobile shells |
| GPU access to Metal, Vulkan, Direct3D 12 and WebGPU | Shared with `@Kernel` ([14](14-numerics-and-ai.md)): Metal from Dovy-AI (Phase 5), the others built for the renderer by Dovy-UI (Phase 5) and reused by `@Kernel` in Phase 8 |
| Text shaping, Unicode segmentation, locales | The standard library ([17.4](17-standard-library.md), [17.6](17-standard-library.md)) |
| Fibers on the UI thread, structured concurrency, shareability | [11](11-concurrency.md) |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
