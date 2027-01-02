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
import dovy.ui.*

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
- **Effects.** `onAppear { }`, `onChange(of = x) { }` and `task { }` start work tied to the component's life; a `task` is a fiber cancelled when the component leaves the tree (structured concurrency, [11](11-concurrency.md)), so a screen that is closed stops what it started. A `task` runs on the UI fiber, between frames, unless it says otherwise (`task(on = Pool.Default) { }`); work that must not delay a frame leaves the UI fiber that way, and comes back through state.
- **The UI thread.** Components and their state run on one fiber pinned to the platform's UI thread. Other fibers change what the interface shows through shareable models or channels; the compiler's shareability checks ([11.5](11-concurrency.md)) make a race with the interface a compile error.
- **Lists.** `LazyColumn`, `LazyRow` and `LazyGrid` build only the items on screen, keyed by an identity the program gives, so a list of a million rows scrolls as fast as one of ten.
- **Ambient values.** `ambient<T>()` reads a value provided by an enclosing component with `provide(value) { }`. A `@View` that reads an ambient without a default *requires* it: the requirement is part of its signature, inferred by the compiler and shown by the IDE; a caller either provides it or requires it in turn, and `ui.run`, `render { }` and `@Preview` must discharge every requirement. A requirement nobody discharges is a compile error. The toolkit's own ambients (theme, locale, text direction, size class) always have defaults.
- **Errors inside a component.** `ErrorBoundary(fallback = { e -> ... }) { }` shows its fallback in place of its content when a body or a handler below it fails. Without one, the failing component alone is replaced, by a marked placeholder in development builds and by nothing in release builds; the rest of the window keeps working, and the error is logged with the component path and source line first.

### Identity

Everything that persists across a rebuild (state, focus, scroll positions, handles, overrides, saved state, live reload) belongs to an element's **identity**, and identity is defined once:

- An element's identity is the path of (call site, key) pairs from the window to it. The call site is a constant the compiler gives each component call in the source; the key is optional, given with `key = x` on any component call, or with `key(x) { }` around any block, not only in lazy lists.
- Two calls from the same call site under the same parent, as in a loop, are told apart by key. A loop that builds components without a key is a compile error, as it is for lazy lists.
- **Moves keep the element.** Inside one identity scope (a `@View` body), an element whose key is found at another place after a rebuild is moved with its state, focus, scroll position, handles and overrides, not rebuilt. The arms of an `if`, a `match` or an `Adaptive` belong to one identity scope: a component called with the same type and the same key, or with no key the only call of that component in each arm, is the same element in every arm. In `Mail` (30.4), `MessageList` keeps its state, scroll position and focus when the window crosses a size class, with no code from the program.
- Live reload matches state by the same identity, so adding a line above a `state(...)` does not move state to another component (30.8).

### How a change updates the interface

- **Rerun with skip.** The unit that runs again is the smallest enclosing **scope** that read the changed state: a `@View` body or a content lambda (`Row { ... }`). On a rerun, each call is matched to its existing element by identity; a child whose arguments equal those of the last run is **skipped**, its function not called. Arguments the compiler proves constant are neither stored nor compared. No virtual tree is built or diffed.
- **Reads in layout and drawing.** State read only while laying out or drawing (inside `Modifier.offset { }`, `draw { }`, or an `animate` value) makes only that phase run again, with no rerun of any scope.
- **The frame's phases**, in order: events (input, timers, model changes, finished tasks, and their handlers), rebuild, layout, `onLayout`, focus, semantics, drawing. Handle properties (`bounds`, `focused`, `visible`) are observable state: read in a body, they subscribe it. A state write or a handle action during rebuild is a compile error where the compiler sees it, and a diagnostic of the inspector and `ui.test` otherwise; they belong in handlers, effects, tasks and `onLayout`. `ui.find` during rebuild sees the last complete frame.
- **Gated.** `ui.test` counts reruns: `expect(screen.reruns(of = byType<Row>())).toBe(0)` after a change that should not touch it, and the inspector's redraw counts (30.8) are the same numbers.

### Components as types

Each `@View` function `F` also declares a handle type `F`, generated by the compiler, which `byType<F>()` and `ref<F>()` name. A component publishes typed actions and readable values in an `expose { }` block, whose functions and properties become members of that type (a date picker exposes `open()` and its shown `month`). Each function in the block spells out its parameter types and each value is a `let` with a name and a written type; the block holds nothing else, and is run as part of the body, so the published actions close over its state and the values are read when the body last ran. `handle.view<F>()` (and `query.view<F>()`) gives the typed handle, or `null` when the element is not an `F`. Every `@View` accepts `modifier`, `key` and `ref` without declaring them, applied to its **root**: the single element its body emits, or, when it emits several or none, a layout-transparent group element made for it, so no package can forget them. The group's members are laid out as if the component's parent held them, so a modifier that sizes or pads does nothing on it; it is given the box that covers its members, which hit testing, painting and queries use, and it is not a focus stop of its own. Whether the body emitted one root is known after it runs: when that changes, the body runs again in the other shape in the same frame. They come after the component's own parameters, are given by name (`Tally("a", key = name, modifier = Modifier.padding(8.dp))`), and a component that declares one of them itself keeps its own. A component whose root is another component's call hands its `modifier` and `ref` on to that root. A `Ref<T>` given to a component that is not a `T` is a failure.

## 30.3 Rendering

Dovy-UI owns the whole path from the tree to the pixels:

| Stage | What it does |
|---|---|
| Layout | Measures and places components in one pass with constraints in, sizes out (30.4); results are cached and recomputed only below a change |
| Display list | Each component records drawing commands (paths, text runs, images, shadows, clips, effects) into a list kept between frames |
| Rasterization | A GPU renderer turns the lists into pixels: Metal on Apple systems, Direct3D 12 on Windows, Vulkan on Linux and Android, WebGPU on the web with WebGL 2 where WebGPU is missing; a CPU rasterizer for headless runs and tests |
| Text | Shaping by the toolkit's own shaper, with HarfBuzz's results: Arabic joining, and the reordering of the scripts of India, Sri Lanka, Tibet and South-East Asia, whose syllables the caret passes in one step; bidirectional text and line breaking by the Unicode algorithms of the `text` package ([17.4](17-standard-library.md)); the design system's default font is bundled and identical everywhere (Latin, Greek, Cyrillic and symbols), with system fonts a choice of the theme (`Font.system`) and the source of scripts the bundle lacks (on the web, fetched per script on first use); glyphs without hinting and with greyscale antialiasing on every platform, cached in an atlas |
| Composition | Layers for scrolling, animation and video, composed on the GPU at the display's refresh rate. Rasterization and composition run on a render thread; scroll offsets and animations of transform, opacity and clip advance on that thread without the UI fiber, so a slow component never stutters them; lazy items not ready in time are built over the next frames behind a placeholder of the row's estimated size |

Today, on macOS with Metal, a list or a scroll view set gliding by a fling, the spinners of a window and what the values of `animate` move go on moving while the program's code runs: when the next frame is late by half a refresh, a fiber with a renderer of its own draws the last frame again with the motion carried on, and the UI fiber goes on from where the content was shown. On iOS the spinners and the animated values do the same, and on Linux (X11 and Wayland, drawn by Vulkan) and Windows (Direct3D 12), through the window's own swapchain; the Android shell has the same code, which has not yet run on a device. Frames drawn by the CPU, or read back from the GPU, stay as they are meanwhile. What an animation moves is read from three of its frames: a shape whose place, size or colour kept in step with the animation goes on, any other stays until the UI fiber draws again. A frame with a 3D scene waits for the UI fiber. What `frameClock` drives waits for the UI fiber too. So does all motion on the web: the program and every draw on the page's canvas share the page's one thread.

A wheel or trackpad scroll that comes while a handler runs moves the list at once, on macOS, Windows and Linux (X11 and Wayland). The handler is interrupted after its time slice, as any fiber may be ([11.1](11-concurrency.md)); a second fiber, on the window's own thread, then takes the scrolls out of the system's queue, and the last frame is drawn again with the list moved. Only scrolls are taken, up to the first click or key, which keeps its place in the order, so no handler runs inside another. When the handler ends, the window finds the list where it was shown: it moves once and does not jump. Rows not yet built show as grey bars until then. These wait for the program: a scroll during one long call into C, or during a handler that the system itself calls, as it does on a Mac for a key or a menu; a scroll over an element that handles the wheel itself, a field of several lines or a 3D scene; and every scroll on the web, or where the CPU draws the window.

**Same pixels, defined.** The promise of the same interface on every platform means: the same layout to the device pixel for the same size, density and fonts, and rasterization within a stated tolerance of the CPU reference rasterizer, which is the reference. The GPU renderer draws rectangles, rounded rectangles, borders, gradients and shadows analytically, and glyphs and other paths from coverage masks made by the reference rasterizer's own code, so text and paths match it exactly.

The renderer shares its GPU layer with `@Kernel` and the `gpu` package ([14](14-numerics-and-ai.md)), so a chart or an image filter written as a kernel draws straight into the interface.

**Performance targets**, gated like the others of [chapter 27](27-performance.md): the display's refresh rate, up to 120 Hz, with the 99th percentile frame inside its budget, while scrolling a long list on a mid-range phone; first frame within 100 ms of start on desktop; a native desktop application of moderate size under 15 MB; on the web, the runtime and toolkit under 1.5 MB compressed before the application's own code.

## 30.4 Responsive layout

Responsiveness is part of layout, not a separate mechanism:

- **Constraints.** A parent gives each child a minimum and maximum size; the child picks its size within them. `Row`, `Column`, `Stack`, `Grid` (with named areas, fractions and `auto` tracks), `Flow` (wrapping), `Scroll` and `Split` cover what flexbox and CSS grid do. `Modifier.scrollBar(width, thumb, track)` on a `Scroll`, a lazy list, a `DataTable` or a `TextArea` gives it a bar in a strip its content leaves free: the thumb shows the share seen and is dragged, and a press on the track brings it there.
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
- **Device facts as state.** Orientation, safe areas (notches, rounded corners, the keyboard), the pointer kind (touch, mouse, pen), hover, the text size and the window's size are state, read through the `Device` ambient (`device()`), so a change re-lays out only what reads it. Touch targets grow to 48 dp under touch.
- **Adaptive components.** The standard components adapt by themselves: navigation (`NavigationSuite`) shows as a bottom bar, a rail or a drawer; dialogs become full-screen sheets on compact widths; menus become bottom sheets under touch; tables become lists of cards.
- **Right-to-left** layouts mirror automatically from the locale ([17.6](17-standard-library.md)).

## 30.5 Styling and theming

- **Styles are values.** A `Theme` holds colors, type scale, shapes, spacing and motion as typed tokens; components read tokens, never raw values, so a theme change restyles an application at once. Light, dark and high-contrast variants follow the system setting unless the application chooses.
- **One design system by default**, Dovy-UI's own, the same on every platform. An application may supply its own theme, or a platform-flavored one (the `ui.theme.cupertino` and `ui.theme.material` packages), without changing its components.
- **The standard components** cover what applications need without a third-party kit: text input (`TextField`, `SecureField`, `TextArea`), actions (`Button`, `IconButton`, `Link`, `MenuButton`), choices (`Checkbox`, `Switch`, `RadioGroup`, `Select`, `Slider`, `Chip`, `DatePicker`), entries (`InputChip`), navigation (`Tabs`, `NavigationRail`, `NavigationBar`, `NavigationSuite`, the router), data (`DataTable`, lazy lists and grids), surfaces (`Card`, `Dialog`, popups, tooltips, toasts) and status (`ProgressBar`, `Spinner`, `Badge`, `Avatar`, `Icon`). Each carries its role, label and state for assistive technology, answers its platform's keys, and is a type for `byType<T>()` (30.10).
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

On Wayland the window draws at the compositor's scale, whole or fractional (wp-fractional-scale-v1, the frame shown at the window's size through wp-viewporter), and where the compositor draws no borders (GNOME), the window draws its own title bar: its title and buttons to minimize, maximize and close, a press on the bar moving the window and a double press maximizing it (`Window.drawTitleBar`, whose `WindowAction`s the shell turns into the compositor's requests).

`Window.onCloseRequest` is asked when the person closes the window (its button, the menu, the system): `false` keeps it open, for a program that must finish or ask first and closes the window itself later. `Window.minWidth` and `minHeight` are the smallest content the person may shrink it to (macOS, Linux). `Modifier.pointer(shape)` gives the mouse pointer its shape over an element (`PointerShape`: the arrow, text, the two resizes), kept while a drag that began there lasts (macOS, Windows, X11; not yet on Wayland).

Embedding goes both ways: a Dovy-UI view can sit inside a native application (an `NSView`, an `HWND` child, an Android `View`, an HTML element), and a native view, such as a map or a web view, can sit inside a Dovy-UI tree. On X11 the window opens inside another program's window given to `openWindow(parent = ...)`, or named by `DOVY_UI_PARENT` for a program another starts, and `AppWindow.embedNative(window, id)` shows another program's X window over the element with that id, at its place and size, hidden while the element is not shown (`releaseNative` gives it back). On Windows the same calls take an `HWND`: the window opens as a child of another program's, with no frame of its own, and closes with it, and another program's window is a child of the Dovy-UI window until `releaseNative`. Wayland has no embedding between programs. On macOS, which has no views across programs either, both are within one process: `openWindow(parent = ...)` takes the address of an `NSView` and puts the Dovy view (`AppWindow.nativeView`) in it, and `embedNative(view, id)` keeps an `NSView` over the element.

## 30.7 The web

The web build is the `wasm32-web` target ([23](23-targets-and-execution.md)): the application compiles to WebAssembly and draws into a canvas with WebGPU, through the same renderer as every other platform. Because a canvas alone is invisible to assistive technology, to the browser's find and to text input, Dovy-UI keeps a **semantic DOM layer** over it: a tree of transparent, positioned HTML elements mirroring the semantics of what is on screen (roles, labels, links, headings), so screen readers, browser find, links that open in a new tab and keyboard navigation work; and real `<input>` and `<textarea>` elements under focused text fields, so input methods, autofill, spell checking and the mobile keyboard behave natively. Text in the semantic layer is selectable and copyable. The layer must not bring back the cost that rules out DOM rendering: each scroll container is one DOM element moved by a single transform per frame, semantic nodes are created and updated in one batched call per frame off the scroll path, and both budgets are gated: one call into JavaScript per frame while scrolling, and no more DOM nodes than the semantic nodes on screen plus a margin.

For pages that must be indexed by search engines or shown before the WebAssembly loads, `dovy build --target wasm32-web --prerender` runs the components at build time (or on the server, from the same code) and emits static HTML of the first frame, which the application takes over when it starts. The frame is drawn in a window of 1280 by 800, or of the size given (`--prerender=390x844`); the program is built for the building machine too, and run once for it.

The page side is the package `uiweb` (`products/ui/shell-web`): its script draws the frames into the canvas, one changed box at a time, keeps the semantic DOM layer from the changes the program sends (elements put and removed, tree order, focus, title), and sends pointer, wheel, keys, text, composition, the page's size, density and pointer kind back as the toolkit's events. `uiweb.run(title) { … }` shows the program: built for `wasm32-web`, in the page itself, the program calling the script and the script the program; built natively, on a server (`uiweb.serve`), one window per tab, over a WebSocket, with the same messages. `uiweb.prerender` writes the static page of the first frame, its image and its DOM layer.

**Why WebAssembly with Dovy's own renderer, and not JavaScript and the DOM.** Three ways were weighed:

| Option | For | Against |
|---|---|---|
| Compile Dovy to JavaScript and render with DOM elements and CSS | Smallest download; native browser text, selection and accessibility | A second compiler backend with different semantics (64-bit integers, fibers, `Simd`); layout and text by the browser differ from the other platforms, so the same interface would not look or behave the same; performance depends on the browser's layout engine |
| WebAssembly, rendering through DOM elements from Dovy's layout | Native text and accessibility | Every frame crosses into JavaScript to move elements; DOM updates are slower than drawing for dense or animated interfaces; text measured by the browser still differs from the other platforms |
| **WebAssembly, Dovy's own GPU renderer, plus a semantic DOM layer** | The same code, layout, text and pixels as every other platform; the performance of native code and the GPU; one renderer to test | A larger first download (held under 1.5 MB by the target of 30.3); accessibility, find, input methods and indexing need the DOM layer and prerendering, which this design includes |

The third gives the one property the others cannot: the same interface on every platform, tested once. Its costs are paid by design (the semantic layer, prerendering and a size budget) rather than left to each application. The choice is recorded in [decisions](decisions.md).

## 30.8 Tooling

- **Live reload.** `dovy run --watch` loads changed functions into the running application, keeping state, instead of restarting it. Each build is compared with the program that runs. The functions whose bodies changed, and the functions, types, method tables and globals that are new, are compiled alone, by the per-function code generation of 21.3, into a patch, a shared library the window loads between two frames; the program itself is not built again. Each old function is called through a slot of its own, which it reads first, and the patch's code is put in it, so a call site, a closure and a method table all reach the new code, and no code is written, which signed or read-only code pages (macOS, Windows) allow. Every component then runs again with its state as it is: a state is found by its component and the name of the variable it is given to (`@BindingName`, 13.2), so states may be added, moved and removed around it, and one whose type changed starts again and is named. Two builds number nothing alike, so each thing is matched by what it is: a function by its name and signature; a function the compiler made, such as a closure or the release of a type, by what it does; a type descriptor and a method table by what they hold; a `lazy let` by its name and its initializer, so one whose initializer changed is computed again. A closure that lives on is replaced when it captures the same variables. A change elsewhere in a function's file does not patch it. The program restarts, with its state saved and taken back by the same names, when a type it uses has other fields, other methods in its table or other cases, and when what runs once at its start changed, `main` itself for one. A watch's builds check again only the bodies a change touched (21.3). Patches are loaded on Linux, on macOS and on Windows, where the program exports its symbols and each patch, a DLL, imports them from it by the name the program runs under: its code reaches the program's data by MinGW's relocations (`windows-*-gnu`), or through the import pointers MSVC's linker makes (`windows-x64`, `windows-arm64`). A program that Microsoft's own linker links, on Windows, is started again after each change instead: that linker does not yet read all the names a patch needs. `dovy run --watch --target T` runs a program of another system under the program that runs its tests there (19.12), Wine for Windows. An Android application takes its patches on the emulator or the phone it runs on: `dovy run --watch --target android-x64` (or `android-arm64`) builds, installs and starts it through `adb`, and sends each patch to the application's own folder. An iPhone loads no code that is not signed, so an application on one can only be started again.
- **Previews.** A function marked `@Preview` renders in the IDE plugins (18.5) at chosen size classes, themes, text sizes and locales, side by side.
- **Tests.** Component tests, run headlessly on the CPU rasterizer without the application, and application tests, which launch the real application on each platform and use it as a person would ([30.12](#3012-testing-component-tests-and-application-tests)).
- **Inspector.** `dovy dap` shows the component tree, each component's state, layout bounds and redraw counts, and the frame timeline.

## 30.9 Focus and the keyboard

Keyboard focus is where cross-platform toolkits most often fail their users: in Flutter, focus order is computed from the positions of widgets on screen (`ReadingOrderTraversalPolicy`), so it moves when layout, text direction, scrolling or an animation changes; an explicit `OrderedTraversalPolicy` holds only inside its own `FocusTraversalGroup`; every focusable widget needs a `FocusNode` object that the program must create, keep and dispose; and focus is lost or sent to the root when a widget is rebuilt with another key. Dovy-UI makes focus a property of the tree, decided by rules a reader can apply by hand:

- **One order, written, never guessed.** The Tab order is the order in which focusable components appear in the tree, which is the order of the source. Positions on screen never change it: layout, right-to-left, scrolling, transforms and animation leave it as it is. `Shift+Tab` walks the same order backwards.
- **Groups are units.** `FocusGroup { }` makes its content one unit of the enclosing order. With `tab = Tab.Each`, the default for plain groups, Tab enters the group, visits every member, then leaves. With `tab = Tab.Single`, the group is **one Tab stop**: arrow keys move inside it, and it remembers its last focused member by identity and returns to it when Tab comes back. Components with a composite role (`Role.Grid`, `Role.List`, `Role.Tree`, `Role.Toolbar`, `Role.Tabs`, `Role.RadioGroup`, `Role.Menu`) are `Tab.Single` by default, those from packages included, because the rule follows the declared role; leaving a grid of a million rows takes one Tab. Inside a grid cell that holds several controls, Enter goes into the cell and Escape comes back out; Home, End, Page Up, Page Down and type-ahead belong to the same structural navigation.
- **Local numbering.** A member of a group is a direct focus stop of it: a focusable component or a nested group, looking through components that are neither. `Modifier.focusOrder(n)` may sit on any component, which then moves as a unit with its own inner order; the numbers are local to the group, never compared with numbers in other groups. Members without a number keep their source order after the numbered ones. Two members with the same number is a compile error when the numbers are constants and a diagnostic of the inspector and `ui.test` otherwise. `Modifier.focusBefore(id)` and `focusAfter(id)` cover the common "this one first", and `handle.override { focusOrder = 1 }` reorders a package's component without its code.
- **Arrow keys follow structure.** Directional navigation (arrow keys, a TV remote's D-pad, a game controller) moves by the structure that holds the focused component: left and right in a `Row` or `LazyRow`, up and down in a `Column` or `LazyColumn`, by row and column index in a `Grid` or `LazyGrid`, and out to the enclosing container at an edge. Arrows are visual: under right-to-left, Left moves to the next member of a `Row`. `Flow` navigates by its laid-out lines; `Grid` by its tracks, a spanning cell belonging to every track it covers; `Stack` only between its focusable layers, in tree order. Entering a container by an arrow picks, in this order: the member last focused there (when the container remembers, which `Tab.Single` groups do by default and others with `remember = true`), else the member at the same index when the two containers are siblings of the same kind and size, else the member that overlaps the departing element most on the crossing axis, else the first in tree order; geometry is a tie-break of entry here, never an order. Each container kind implements one function, `navigate(from, direction)`, so a package's custom layout takes part by writing it and gets tree order if it does not. Geometry is used as the rule only inside `FocusGroup(directional = Directional.Spatial)`, chosen by the program, and then with fixed tie-breaks: overlap on the axis first, then distance, then tree order.
- **Geometry checks the order, never sets it.** Where named grid areas, `Adaptive` arms, a `Stack` or transforms make the source order visibly different from the reading order, `ui.test` (`toHaveFocusOrderMatchingLayout()`, and every audit) and the inspector report where the Tab order runs against the visual reading order by more than a tolerance, per size class and for right-to-left, and name the `FocusGroup` or `focusOrder` that fixes it.
- **Focus belongs to identity, not to an object.** There is no focus node to create or dispose. Focus is held by a component's identity (its place in the tree, or its key in a lazy list), so it survives a redraw, a reordering of the list and a move between containers with the same key. `focused()` is state that a component reads; `Modifier.focusable()` and the standard input components are focusable without any setup.
- **Focus always lands somewhere defined.** When the focused component leaves the tree, focus moves to the next member of its group, else the previous, else the group's own container; never to nowhere, and never silently to the window. A focused component scrolled out of view by the keyboard is scrolled back into view with the theme's margin; a lazy list keeps the focused item built even while it is off screen.
- **Modal surfaces trap focus and give it back.** `Dialog`, `Sheet`, `Menu` and `Popover` are focus traps: Tab cycles inside them, and focus cannot reach what is behind them. When they close, focus returns to the component that opened them, or to its successor if it is gone. The same restore holds for a route returned to by Back, a tab selected again, a window activated again and an application resumed: each gets its previous focus back by identity.
- **Autofocus is decided once, after layout, and never steals.** `Modifier.autofocus()` takes effect in the frame the component first appears, after layout and before drawing, so there is no race with the first frame, and only while its window, route or trap is appearing or focus is on a fallback target: a field that appears when a `load` finishes never takes the keyboard from where the user is typing. Two `autofocus` components in one window or trap are a lint warning, and the first in tree order wins.
- **One order for the keyboard and for assistive technology.** The screen reader's reading order is the same tree order as the Tab order, so the two never disagree; `FocusGroup` and `focusOrder` move both together.
- **A focus ring when the keyboard is used.** The theme draws a visible focus indicator for keyboard focus (a token, with a contrast check in `ui.test`) and hides it while the pointer or touch is used, as the platforms do.
- **Shortcuts are commands.** A `Command` has a name, keys per platform (`Mod+S` is `Cmd+S` on Apple systems and `Ctrl+S` elsewhere), an `enabled` state and an action. A component declares its commands with `commands { }`. A key press goes, in this order, to: the input method while it is composing (Enter commits a composition and reaches nothing else); the focused component's own keys (a button's Space and Enter, a text field's editing keys, Enter in a multi-line field); the commands from the focused component up to the window; and last the default and cancel buttons of the enclosing form, dialog or window (`Button(role = ButtonRole.Default)` takes Enter, `ButtonRole.Cancel` takes Escape). A disabled command stops the resolution, as a greyed menu item does, unless declared `passThrough = true`. The menu bar on macOS and context menus are built from the same commands. Two commands bound to the same keys at the same level are reported by the inspector and failed by `ui.test`, and keys a platform reserves cannot be bound there. There is no separate layer of intents and actions to wire.
- **The system's setting is followed.** On macOS, Tab visits buttons and other controls only when the system's keyboard navigation setting is on, as native applications do; text fields and lists are always stops.
- **Testable.** `ui.test` gives `tabOrder()` (the list of components Tab visits, by role and label), `pressTab()`, `pressArrow(dir)` and `focused()`; the inspector draws the order as numbers over the window.

```kotlin dovy
@View
fun Login(model: LoginForm) = Column(gap = 12.dp) {
    TextField(model.user, label = "User", modifier = Modifier.autofocus())
    SecureField(model.password, label = "Password")
    Row(gap = 8.dp) {
        FocusGroup {                                              // one unit: Tab visits Sign in, then Cancel
            Button("Cancel", role = ButtonRole.Cancel, modifier = Modifier.focusOrder(2)) { model.cancel() }
            Button("Sign in", role = ButtonRole.Default, modifier = Modifier.focusOrder(1)) { model.submit() }
        }
    }
    commands {
        Command("Sign in", keys = [Mod + Key.Enter], enabled = model.valid) { model.submit() }
    }
}

test "login tab order" {
    let screen = render { Login(LoginForm()) }
    assert(screen.tabOrder().labels() == ["User", "Password", "Sign in", "Cancel"])
}
```

## 30.10 Direct manipulation of any element

Any element can be found and acted on, in one line, from any code of the window, whoever wrote the element and whether or not it is built yet (built: laid out in the window's tree now; a lazy item off screen, a closed tab or another route is not built). A declarative description stays the main way to build an interface, but a program is never forced to plan, before an element is built, every way it will ever act on it. That planning is what makes Flutter hard to work with: its tree is hidden behind `build()`, so each action on a widget needs a controller, a `GlobalKey` or a lifted piece of state prepared in advance, and acting on a widget that comes from a package means changing the package's code.

- **Find.** `ui.find(...)` returns a `Query`, by `byId` (a name given with `Modifier.id("save")`), `byRole`, `byLabel`, `byText`, `byType<T>()`, `byPart`, or a predicate, combined with `and`, `inside` and `near`; the same finders as the tests. A `Query` is lazy and evaluated again each time it is used; `.first()`, `.last()`, `.at(n)` and `.all()` resolve it to `Handle`s. Acting on a `Query` directly is allowed everywhere and is **strict**: exactly one match, or an error that lists the matches (in tests after waiting, at run time a `Result`), so the same line reads the same in the program, a component test and an application test. `handle.find(...)` searches inside one element. `ref<T>()` gives a typed handle to an element the program builds itself (`TextField(..., ref = field)`).
- **Three reaches, each exact.** Finders see what is built. `item(index)`, `item(key)` and `cell(row, column)` reach by position or key, built or not. **Lazy search** reaches unbuilt items by what they say: a lazy container may declare its items' semantics from the data alone (`LazyColumn(rows, key = { it.id }, label = { it.name })`), and then `byLabel` and `byText` find an unbuilt item without building any; the standard components built on lazy containers (table, list, grid, tree, picker) declare it. For a container that does not, `find(..., reach = Reach.Scroll)` builds through it in bounded steps until the element is found. Test actions use that reach by default, so `app("Country").click()` works with no scroll code, and a failure names the lazy containers it searched. A closed tab, a collapsed section or another route is reached through what shows it (`router.go(...)`, `tabs.select(...)`), never by `find`.
- **Into every package.** Queries and handles reach through the whole tree of the window, into elements built by other packages, with no cooperation from their authors and no change to their code; a package cannot hide its elements from `ui.find`. Structure is found by semantics, not by a package's own types: what accessibility already requires (a role, a label, the rows and columns of a grid, the items of a list) is what queries read, so an element that fails the accessibility check of `ui.test` is the only kind that cannot be found this way.
- **Reaching in stays safe.** A package names the parts it stands behind with `Modifier.part("header")`, found with `byPart("header")`: finders by role, label, id and part are its stable surface, and `byType` of a type the package does not export still works, with a lint ("reaches into the internals of package X"). A query in statement position that matches nothing, and an override or rule that has matched nothing since it was set, are reported by the inspector and failed by `ui.test` with the near misses, so an upgrade that moves a package's internals is never silent. The text of a `SecureField` is readable only through its binding or the `ref` of the code that built it, never through a found handle, and is redacted in traces and the inspector. Reaching outside its own elements is a capability a dependency declares in its `dovy.toml` (`ui.reach = true`), shown by `dovy explain`; the application's own packages always have it.
- **Act.** Every handle offers the same core: `focus()`, `scrollIntoView()`, `hide()` and `reveal()` (not `show()`, which is every type's text, 4.8), `enable()` and `disable()`, `click()`, `bounds`, `visible`, `focused`, and `style { }`. Each kind of element adds its own typed actions: `text`, `selection` and `insert(...)` on a text field, `value` on a slider or checkbox, `scrollTo(...)` on a scroll, `play()` and `seek(...)` on an animation, `open()` and `close()` on a menu or panel, and whatever a component publishes in `expose { }` (30.2). A hidden element keeps no space, leaves the Tab order and the reading order, and is still found, with `visible == false`.
- **Who wins: one rule with three cases.**

| The property is | A write through a handle |
|---|---|
| Bound two ways to state (`TextField(model.title)`, `Slider(model.volume)`) | Writes the state, so the code and the screen never disagree |
| Declared from an expression or a constant, or not exposed at all | Is an **override**: a layer above the declared value, kept until cleared. `enable()`, `disable()`, `hide()`, `reveal()` and `style { }` are overrides by definition |
| An action with no stored value (`focus()`, `click()`, `scrollIntoView()`, `open()`) | Runs once |

When the declared value under an override changes, the override stays on top, and the inspector and test reports show "declared value changed under an override"; `override(until = Until.DeclaredChange) { }` gives way to the next change instead. `handle.overrides` lists the layer, and `handle.declared.enabled` reads the value under it.
- **Children by position or key.** A handle gives its children with `item(index)` and `item(key)`, and a grid's with `cell(row, column)` and `cell(rowKey, columnId)`, each itself a handle. Indices count from 0 and follow the view: a grid's rows and columns are counted in their shown order after sorting and filtering, headers excluded (the web's semantic layer maps them to ARIA's indices, which count from 1); a spanning cell answers for every row and column it covers. Acting on a child of a lazy container that is not built, because it is off screen, builds it and scrolls it into view first, in the same frame; a cell of a page of data not loaded yet makes the action wait for the page, and `.current` is `null` until then. Any lazy container, a package's included, implements the `LazySource` contract (a count, a key and a build by index, an estimate of positions, and optionally an index by key and labels from data); the accessibility check fails a `Role.Grid`, `Role.List` or `Role.Tree` that reports more rows than it has built without implementing it.
- **Overrides.** A property set on an element that its own code does not expose (`handle.override { opacity = 0.5; padding = 8.dp }`) is a layer above the declared value, kept until `handle.clearOverrides()` or until its identity leaves the tree, shown in the inspector and in test reports, and redrawn like any state change.
- **Rules, for all of them, built or not.** `container.rule(byRole(Role.Input)) { enabled = false }` is one stored entry applied to every match now and to every match built later, in lazy containers too, removed with the value it returns. It costs one record, not one per element.
- **Identity outlives recycling.** State, overrides and handles follow identity (30.2), not the memory an element happens to use. `state` inside a keyed lazy item is saved by key when the item is recycled, only if it differs from its starting value, and restored when the item is built again; an override on a keyed element survives recycling the same way. Both are kept in a sparse table of the container, cleared when the key leaves the data or the container leaves the tree, with a budget shown in the inspector. A checkbox row scrolled away and back keeps its state, and a form disabled by a rule stays disabled after a scroll.
- **After layout.** `Modifier.onLayout { bounds -> }` and `handle.bounds` give an element's measured size and position. State changed in `onLayout` lays the window out again in the same frame, before anything is drawn, so a program can measure first and adjust after without flicker; layout that does not settle within four passes is reported with the elements involved. A custom layout measures its children with `measure(child, constraints)` and places them with `place(child, x, y)`, with no special object to subclass.
- **Safe by construction.** A handle taken with `item(key)`, `cell(...)`, `byId` or `ref` follows identity: its `.current` is `null` while the element is not built and valid again when it is built again, and an action on it builds it first. A handle to an unkeyed element found by a query is tied to that element, and is `null` once it has left the tree. A query that finds nothing acts on nothing, so acting on something gone is a null check, never a crash. No handle needs disposing. `Handle` is not shareable: using one from another fiber is a compile error (11.5); another fiber acts on the interface through state, as in 30.2.

| Task | In Flutter | In Dovy-UI |
|---|---|---|
| Focus a field when a button is pressed | A `FocusNode` created, kept and disposed in a `State`, passed to the field | `ui.find(byLabel("Title")).first()?.focus()` |
| Put text into a field | A `TextEditingController` kept and disposed, and the cursor reset by hand | `field.current?.insert("…")` |
| Scroll a list to an item | A `ScrollController` and an offset computed by hand; impossible by index for rows of uneven height without another package | `list.current?.item(key = order.id)?.scrollIntoView()` |
| Disable every input of a form, rows not built yet included | A flag threaded through every widget's constructor | `form.rule(byRole(Role.Input)) { enabled = false }` |
| Change how a package's widget looks | Fork or copy the package | `ui.find(byType<DatePicker>()).first()?.override { cornerRadius = 0.dp }` |
| Know an element's size | A `GlobalKey`, a post-frame callback and a second build | `handle.bounds`, or `onLayout` before the frame is drawn |
| Focus a cell of a grid from a package | Change the package to add a `FocusNode` per cell, then scroll it into existence | `ui.find(byRole(Role.Grid)).first()?.cell(row = 2, column = 1)?.focus()` |
| Open a menu or play an animation of a widget | Its controller, exposed by its author or not at all | `handle.open()`, `handle.play()` |

## 30.11 What Dovy-UI rules out

Dovy-UI is designed against the failures that make Flutter hard to use. Each rule below is part of the toolkit, and each has the check that keeps it: the compiler, the runtime, `ui.test` or the inspector.

| Area | The failure in Flutter | The rule in Dovy-UI | Kept by |
|---|---|---|---|
| Focus | Order computed from geometry; explicit order holds only inside its group; focus jumps or is lost on rebuild | [30.9](#309-focus-and-the-keyboard): tree order, local numbering in groups, structural arrow keys, focus held by identity, defined fallbacks | Compiler, `ui.test` `tabOrder()`, inspector |
| Learning curve | Widgets, elements, render objects, `BuildContext`, keys, slivers, controllers and mixins all needed early | Three ideas carry an application: `@View` functions, state, and modifiers; nothing else is required until a program needs it | The tutorial path of [the guide](../docs/19-user-interfaces.md) |
| Manipulating the interface | No way to find a widget and act on it; every action planned before the build with controllers and keys; a widget from a package can only be changed by changing the package | Any element found and acted on in one line, from anywhere, into every package, built or not ([30.10](#3010-direct-manipulation-of-any-element)) | Runtime |
| Nesting | Padding, alignment, size and decoration are wrapper widgets, so a few lines of design become deep trees | Padding, size, alignment, background, border, clip and transforms are modifiers or parameters of the component they style | API design |
| Layout errors | "RenderFlex overflowed", "unbounded height", "Incorrect use of ParentDataWidget": found at run time, as a red screen | Child modifiers are typed by their parent (`weight` exists only in a `Row` or `Column`), so misuse does not compile; an unbounded child in a scroll is a compile error where the types show it, and otherwise a diagnostic naming the component path and the fix, while the frame still draws (clipped, with a marker in development builds) | Compiler, runtime diagnostics |
| Measuring | Getting a widget's size needs keys and post-frame callbacks; intrinsic sizes are slow (`IntrinsicHeight`) | `onLayout`, `handle.bounds` and `measure` in custom layouts; intrinsic sizes are cached with the layout | Runtime |
| State management | No official answer: Provider, Riverpod, Bloc, GetX, MobX, Redux; `setState` rebuilds whole subtrees | One built-in model: `state`, `derived`, `shared class` models and signals, updating only the readers of a change | Language and runtime |
| `BuildContext` | Unsafe lookups of deactivated ancestors, contexts used after an `await`, `of(context)` finding nothing | No context object. Ambient values (`theme`, `locale`, an injected service) are read with `ambient<T>()`, checked at compile time against what encloses the component, or given a default | Compiler |
| Lifecycle | `TextEditingController`, `AnimationController`, `ScrollController`, `FocusNode` and subscriptions must be disposed by hand; `setState` after `dispose` | Resources created in a component are owned by it and released when it leaves the tree; `task` fibers are cancelled with it, so no code runs against a removed component | Ownership and structured concurrency (11) |
| Lists and keys | State jumps between rows without keys; `GlobalKey` misuse; no scroll to an index; lists of uneven rows jump when scrolled back; a row's state is lost when it scrolls away unless it asks to be kept alive | Lazy lists and loops of components require a key (a compile error without one); identity is defined (30.2) and moves keep state; `scrollTo(key)`; positions anchored to a key, so rows that change height above the view do not move it; state and overrides of a keyed row survive recycling (30.10) | Compiler, runtime |
| Navigation | Navigator 1.0 and 2.0 (Router) side by side, third-party routers, deep links and the web address bar handled apart; state lost when the system kills the application | One typed router: routes are an `enum` or values with typed parameters, the back stack is state, deep links, the address bar on the web and the system back gesture (predictive back on Android) map to the same routes. A covered route is dehydrated: its elements freed, its `state` values and scroll positions kept by identity, rebuilt on return. `state(saved = true)`, and every state of a serializable type inside a route, is written to the platform's saved-state store, so a killed application comes back where it was | Compiler, `ui.test` |
| Forms | `Form`, `FormField` and `GlobalKey<FormState>` to validate | A form binds to a data class; its validation annotations (`@Range`, `@Length`, `@Pattern`, `@Email` of 24.1) and the conditions of its fields' types (32.2) show errors under each field and gate submission | Compiler |
| Async views | `FutureBuilder` restarts its future on every rebuild; `StreamBuilder` loses state | `load(key) { }` runs once per key and gives `Loading`, `Ready(v)` or `Failed(e)` as state; a `Signal` or channel is read as state | Runtime |
| Text input | Cursor jumps when the controller is set; input methods for Chinese, Japanese and Korean break on the desktop and the web; the keyboard covers fields | The text, selection and composition are one value, set together; text input goes through the platform's own text services (30.6, 30.7); the keyboard is a safe area, and the focused field is kept above it | `ui.test` with recorded input-method sessions |
| Platform look | Cupertino widgets trail iOS releases; scrolling, selection handles and context menus feel foreign | One own design system, versioned; scrolling physics, selection handles, context menus, text services and shortcuts come from the platform shell (30.1) | Platform shells |
| Native calls | Platform channels with string method names, encoding of every value, asynchronous only; Pigeon to type them | Direct typed calls to C, Objective-C and Swift through the C ABI, Java and Kotlin through the Java bridge (15.5), synchronous when the API is | Compiler |
| Plugins | Per-platform plugins of uneven quality, missing on some platforms, abandoned | The common platform services (files, camera, location, notifications, sensors, secure storage, sharing, purchases, biometrics) are part of the `ui` packages, tested on every platform; calling one that a target lacks is a compile error there, not a failure at run time | Compiler, platform test matrix |
| Native views | Platform views (maps, web views) cost frame rate and composition bugs | Native views are composited as platform layers above and below the GPU surface, with the frame-rate target measured with one on screen | Performance gates (27) |
| Jank | Shaders compiled at run time on first use (Skia), and later the new renderer's driver problems on Android | The renderer uses a small fixed set of pipelines known at build time, none generated from the interface's content; their shaders ship precompiled to each platform's intermediate form; the pipeline objects, which drivers build on the device, are created off the UI thread before the first frame that needs each and loaded from the driver's disk cache after the first launch; `@Kernel` effects drawn into the interface join the fixed set of their application. A driver blocklist falls back to the CPU rasterizer, so a bad driver makes an application slower, never broken. Gate: no frame over budget because of pipeline creation, measured on a first launch with a cold cache | Renderer, performance gates |
| Heavy work | One isolate for the interface; other isolates share no memory, so results are copied | Fibers on every core with shared memory, checked for races by the compiler (11.5); work leaves the UI thread with `task` | Compiler |
| Code generation | `build_runner` for JSON, immutable classes and routers: slow and separate from the compiler; macros were dropped | Reflection and annotations at compile time are part of the language (chapter 13); nothing runs beside the compiler | Compiler |
| Reload | Hot reload misses changes to `initState`, enums, generics and static fields; hot restart loses state | Reload at the level of each changed function, keeping state; a change that cannot keep state says which state it reset | Live reload (30.8) |
| Errors | Long stack traces through framework internals; a red or grey screen replaces the whole interface | Errors name the user's component path and source line first, framework frames folded; a failing component is replaced alone, by `ErrorBoundary`'s fallback or a placeholder, and the rest of the window keeps working (30.2) | Runtime, inspector |
| Upgrades | Breaking changes and deprecations each release; Material 3 changed every application's look; Gradle, Kotlin and CocoaPods versions in conflict | The design system is versioned: an upgrade never changes the look unless the application moves to the new version; one build tool, `dovy`, with pinned toolchains; the Gradle plugin is for Android Studio only | Golden tests, release policy |
| Tests | Golden images differ by platform and font; `pumpAndSettle` hangs on endless animations, and `pump` versus `pump(duration)` confuses people; `integration_test` rebuilds the application for each file, runs inside it and cannot touch system dialogs, the back gesture or the background; no video or trace of a failure; weak on the web | Component tests on one CPU rasterizer with bundled fonts and a virtual clock that runs to idle by itself; application goldens replayed on the same rasterizer; application tests that launch the real application on every platform, act through the real input path, wait by themselves, drive the whole device, build once per run and leave a video and trace on failure ([30.12](#3012-testing-component-tests-and-application-tests)) | `dovy test`, `dovy test --app` |
| Accessibility | Semantics added by hand; off by default on the web | Every component carries its semantics; the web's semantic layer is always on (30.7) | Lint, `ui.test` |
| The web | A canvas without find, selection, indexing or links | The semantic DOM layer and prerendering (30.7) | `ui.test`, size budget |
| Size | Several megabytes for an empty application; slow first load on the web | The size and start-up targets of 30.3, gated | Performance gates |
| Memory | Widget, element, render and semantics trees as objects on a collected heap, with headroom for the collector; images decoded at full size | One flat tree per window with semantics in it, reference counting, handles of 16 bytes that cost nothing until used, images at their shown size, caches with budgets trimmed under pressure, memory targets gated and leaks found by tests ([30.13](#3013-memory)) | Performance gates, `app.checkLeaks` |
| Desktop | Several windows, menus and the tray came late or through plugins | Several windows, menus, the tray and drag and drop are part of the desktop shells from the first stage | Platform shells |
| Gestures and scrolling | Gesture-arena conflicts; nested scrolling through slivers and `NestedScrollView` | One scroll model in which nested scrolls hand over to each other by default; collapsing headers are a parameter of `Scroll`; gesture priority is declared (`Modifier.gesturePriority`) | Runtime, `ui.test` |
| Animation | `AnimationController`, `Tween`, `Ticker` and mixins for anything not implicit | `animate(value, spec)` on state, and `Timeline` for sequences; nothing to dispose | Runtime |

The compiler's checks of this table, in detail:

- **Keys in loops.** A component called by each turn of a `for` or `while` loop needs `key = ...` or a `key(...) { }` around it inside the loop.
- **Ambient values.** A function that reads `ambient<T>()` requires a `T`, and so does each function that calls it, unless the call is inside the content of a `provide` of a `T`. Requirements end at the content of a window (`render { }` in tests, a shell's `openWindow { }` and `run { }`): one left there is an error naming the type and a component that reads it. Content passed as a value rather than written in place is not followed, and its read fails at run time instead. `ambientOr(default)` and the toolkit's own ambients (`theme()`) never require.

  ```kotlin dovy
  render { Profile() }                              // error: `Profile` reads `ambient<Session>()`, and nothing above it here provides a `Session`
  render { provide(session) { Profile() } }         // compiles
  ```

- **Child modifiers.** `Modifier.weight` places a child of a `Row` or a `Column`, and `Modifier.span` and `Modifier.cellAt` a child of a `Grid`. In the `modifier` of a component directly inside another container (`Stack`, `Box`, `Flow`, `Scroll`, a lazy list), seen through `if`, `for` and `key(...) { }`, it is an error. Inside a component that is not a container (`FocusGroup`, `Card`, a component of the program), or at the top of a component, the parent is its caller's and is not checked.

  ```kotlin dovy
  Stack { Text("a", modifier = Modifier.weight(1)) } // error: `weight` places a child of a `Row` or a `Column`, and this is in a `Stack`
  ```

The `ui` package tells the compiler which functions these are with annotations of its own (`@AmbientRead`, `@AmbientProvide`, `@AmbientRoot`, `@AmbientDefault`, `@ChildOf`, `@Container`), recognised by name like `@View` and `@Component`; another toolkit may mark its own functions the same way.

## 30.12 Testing: component tests and application tests

Dovy-UI has two kinds of interface tests, with one API between them. **Component tests** check a part of the interface without running the application; **application tests** build and launch the real application and use it as a person would, then check what it shows. Both find elements and act on them with the finders and handles of [30.10](#3010-direct-manipulation-of-any-element), so a step written in one reads the same in the other, and so does the code that drives the interface at run time.

### Component tests

`render { }` builds components in the test's own process, with no window and no application: headless, on the CPU rasterizer, with the fake clock of [19.7](19-testing.md#197-mocks-stubs-spies-and-fakes), in milliseconds each. They run with `dovy test` beside the unit tests and check behaviour, semantics, focus order (30.9), golden images (identical on every machine: one rasterizer, bundled fonts), accessibility, every size class and 200% text size.

**Run to idle.** After every action and inside every `expect`, a component test runs the UI fiber until nothing is runnable and no state is dirty, then moves the virtual clock to the next due timer, and repeats until the expectation holds or the virtual time limit passes (10 virtual seconds by default). It never waits for the screen to be still, so an endless animation cannot block it: it only ever advances to the next timer. A `click()` followed by `toHaveText` sees the end of a 300 ms `animate` or a debounced `task` with no code from the test. `screen.advance(d)` and `screen.frame()` stay for exact control, and `render(clock = Clock.Manual) { }` turns the automatic advance off.

```kotlin dovy
import dovy.ui.test.*

test "the counter cannot go below zero" {
    let screen = render { Counter(start = 1) }
    screen.find(byLabel("−")).click()
    expect(screen.find(byRole(Role.Text))).toHaveText("0")
    expect(screen.find(byLabel("−"))).toBeDisabled()
}
```

### Application tests

A test that calls `launch()` is an application test. `dovy test --app` builds the application, starts it as its own process on the chosen platform, and drives it from the test through a connection to the running program:

```kotlin dovy
import dovy.ui.test.*

test "a new user signs up and sees the welcome screen" {
    test.http.on(Post, "https://api.example.com/users").returns(201, json)   // before the application can call
    let app = launch(fakes = [test.http, test.clock])          // the real application, in its own process

    app.find(byLabel("Sign up")).click()
    app.find(byLabel("Email")).type("ada@example.com")
    app.find(byLabel("Password")).type("correct horse battery")
    app.keyboard.press(Key.Enter)

    app.device.allowPermission(Permission.Notifications)      // the system's own dialog
    expect(app.find(byRole(Role.Heading))).toHaveText("Welcome, Ada")
    expect(app).toMatchGolden("welcome.png", mask = [byRole(Role.Image)])
}
```

- **Like a person, through the real stack.** Clicks, taps, swipes, drags, scrolls, keys and text reach the application through the platform's own input path (the window system on the desktop, the simulator or the device's input on iOS and Android, real browser events on the web), not by calling handlers, so the shell, hit testing, gestures, input methods, the renderer and accessibility are all exercised. Text is typed key by key, or through the input method for composed scripts. Input is sent at one of two named levels: `Input.System`, events posted to the operating system (exclusive and serial, the default with one worker and for `app.device` steps), and `Input.Window`, events posted to the application's own window queue below the window manager and above the shell (parallel, and it never takes the developer's pointer; the default when tests run in parallel on macOS and Windows). Linux and the web are parallel at the system level already, since each instance gets its own headless compositor or browser context. Reports say which level each test ran at.
- **Waiting is built in.** Every action waits until its target is on screen, enabled, **stable** and the topmost element at the point it will touch; every `expect` retries until it holds or the test's time limit passes. Stable means that the target's own bounds are unchanged for two frames in a row, or that its motion is a declared endless animation (`animate(..., repeat = forever)`), in which case the action uses its bounds in the current frame; nothing waits on the rest of the screen. Waits are evaluated inside the application at the end of a frame, so there is no polling race. Tests have no sleeps and nothing like Flutter's `pumpAndSettle`, which hangs on any endless animation.
- **The whole device.** `app.device` drives what lies outside the application: system permission dialogs, notifications, the share sheet and file pickers, the back button and gesture, sending the application to the background and back, killing and restoring it, rotation, dark mode, text size, locale, the network going away, deep links, the clipboard and biometric prompts (simulated where the platform has a simulator). Flutter's `integration_test` runs inside the application and cannot touch any of these without another tool.
- **Fakes or the real world.** `launch(fakes = ...)` starts the application with the fakes of 19.7 (HTTP, clock, file system, database, network, environment) controlled from the test; without them it talks to whatever its configuration names, such as a staging server. A fake clock follows real time until the test calls `test.clock.pause()`, `advance(d)` or `set(...)`; `launch(paused = true)` holds the application before `main` until the test has set its fakes up.
- **Nothing of the tests ships.** `dovy test --app` builds a test variant of the application: the agent that answers the test's connection, and the fakes, are compiled in only under that feature, and `dovy explain` and the size report show that a release build has neither. `dovy test --app --black-box` drives an unmodified release build through input and accessibility alone, with no fakes, for store-candidate checks.
- **Checks.** Semantics and text, element state, golden images of the window with masks for what changes (taken by replaying the frame's display list on the CPU reference rasterizer inside the application, identical on every platform; `toMatchGolden(..., source = Golden.Screen)` compares the real GPU frame against the same golden with a stated perceptual tolerance, which is also the conformance test of each GPU backend), an accessibility audit of every screen the test visits (`expect(app).toBeAccessible()`, and always with `--audit`), frame times (`app.measureFrames { scroll... }` with `toHaveP95Below(8300us)`), application logs, and that the application did not crash or log an error.
- **Every platform from one test.** `--platform` chooses macOS, Windows, Linux, the web (`--browser chromium`, `firefox`, `webkit` or `all`), the iOS simulator, an Android emulator, or a connected device by name (`--device "Pixel 9"`); `--platform all` runs the same test on each. On Linux continuous integration machines `dovy` brings its own headless compositor and GPU-less rendering, so no display is needed. `@When` skips a test on a platform.
- **Fast enough to run often.** The application is built once per run, not once per test file as Flutter does; each test gets a fresh application state through a reset over the connection instead of a new process, unless it asks for one with `launch(fresh = true)`. A reset cancels the root task scope, closes every window, runs the initializers of lazy globals again, resets the fakes, wipes the application's storage sandbox and runs `main` again; anything the runtime cannot prove clean (a native view, a permission already granted) restarts the process for that test. Tests run in a random order by default, with the seed printed, so a dependence on order shows at once. Tests run in parallel, one application instance each, and split across machines with `--shard 2/8`. `dovy test --app --watch` keeps the application running and reruns the tests after each change, with live reload (30.8).
- **Failures explained.** A failing application test leaves a trace in `target/test/app/`: a video of the run, a screenshot and the element tree at each step, the timeline of actions, waits and frames, the application's logs, and the step that failed with the elements that nearly matched. `dovy dap` opens the trace and steps through it like a recording. A test that passes only on a retry (`--retries 2`) is reported as flaky, not as passed.
- **Recorded from use.** `dovy test --record` opens the application and writes the test as a person uses it, with semantic finders (`byLabel`, `byRole`), never screen positions, ready to add `expect` lines to.

### What is taken from Flutter's test APIs

Flutter's testing is the part of it worth keeping. Its APIs were studied (`flutter_test` with `WidgetTester`, its finders and matchers, `integration_test`, the older `flutter_driver`, golden files, the accessibility guidelines, and Patrol, the community tool that adds what `integration_test` lacks), and their good ideas are kept here, in one API for both kinds of test:

| In Flutter | Kept in Dovy-UI as |
|---|---|
| `find.text`, `find.byKey`, `find.byType`, `find.byIcon`, `find.byTooltip`, `find.bySemanticsLabel`, `find.byWidgetPredicate` | `byText`, `byId`, `byType<T>()`, `byIcon`, `byTooltip`, `byLabel`, `byRole`, `byPredicate { }` |
| `find.descendant`, `find.ancestor`, `.first`, `.last`, `.at(n)` | `inside(...)`, `containing(...)`, `near(...)`, `.first()`, `.last()`, `.at(n)` |
| Patrol's short finders, `$('Sign in').tap()` | `app("Sign in").click()`: a string finds by label, then by text |
| `findsOneWidget`, `findsNothing`, `findsNWidgets(n)`, `findsAtLeastNWidgets(n)` | `toFindOne()`, `toFindNone()`, `toFind(n)`, `toFindAtLeast(n)`, with the near misses listed on failure |
| `tap`, `longPress`, `enterText`, `drag`, `fling`, `scrollUntilVisible`, `ensureVisible` | `click`, `longPress`, `type`, `drag`, `fling`, `scrollIntoView` (done by every action first) |
| `TestGesture` (pointer down, move, up), multi-touch | `pointer.down`, `moveTo`, `up`; `touch.pinch`, `touch.rotate`, several fingers |
| `sendKeyEvent`, `simulateKeyDownEvent` | `keyboard.press(Mod + Key.S)`, `keyboard.type("...")`, with the platform's modifier |
| `pump()`, `pump(duration)`, `pumpAndSettle()` | Waiting by default; for exact animation tests, `screen.frame()` and `screen.advance(300ms)` step the clock frame by frame; nothing waits for "settled" |
| `TargetPlatformVariant.all()`, `ValueVariant` | `@Variants(platform = all, size = all, theme = [Light, Dark], textScale = [1.0, 2.0], locale = ["en", "ar"])` runs a component test once per combination, in process |
| `tester.view.physicalSize`, `devicePixelRatio`, text scale | `render(size = ..., density = ..., textScale = ..., platform = ...) { }` |
| `matchesGoldenFile`, `flutter test --update-goldens` | `toMatchGolden("name.png")`, `dovy test --update-goldens`, with a side-by-side and difference image on failure |
| `meetsGuideline(androidTapTargetGuideline, iOSTapTargetGuideline, labeledTapTargetGuideline, textContrastGuideline)` | `toMeet(Guideline.tapTargets, Guideline.labels, Guideline.contrast)`, and all of them in every audit |
| `matchesSemantics`, `ensureSemantics` | `toHaveSemantics(role = ..., label = ..., actions = [...])`; semantics are always on |
| `takeException()` | An error inside the interface fails the test unless it is expected with `expect(screen.errors)...` |
| Mocked platform channels (`setMockMethodCallHandler`) | Fakes of the platform services (`test.platform.camera`, `location`, `files`, `notifications`), typed |
| `integration_test`'s `traceAction`, `watchPerformance`, `takeScreenshot` | `measureFrames { }` with frame-time expectations, `app.screenshot("name")` kept in the report |
| Patrol's native automation (`grantPermission`, `pressHome`, `openNotifications`, dark mode, airplane mode, native views) | `app.device` (above), on every platform with a simulator, and native views found like any element |
| Patrol's one build for all tests, sharding, development mode with hot restart | Built once per run, `--shard`, `dovy test --app --watch` |
| Firebase Test Lab and other device farms | A runner program per platform (19.12) that sends the build to a farm and passes the results back |

`dovy test` runs component tests by default, `dovy test --app` the application tests, and `dovy test --all` both; reports are the same JUnit XML and TeamCity formats as the other tests (19.12).

## 30.13 Memory

Direct access to every element (30.10), semantics that are always on (30.1) and application tests (30.12) must not make applications heavy. Flutter applications are: a widget tree, an element tree, a render tree and, when accessibility is on, a semantics tree, all objects on a traced heap, rebuilt and collected by a garbage collector that needs headroom above what is live. Dovy-UI holds one compact tree and pays for a feature only where it is used:

- **One tree, stored flat.** A window's elements live in an arena owned by the window, one record per element in structure-of-arrays form (kind, parent, first child, next sibling, layout box, flags, a slot for state), addressed by index, with no object and no pointer per element. Layout results, semantics (role, label, value, the row and column of a cell) and the display list live beside it in the same arena, so there is no second or third tree. Event handlers, explicit semantics, layout caches and the like are sparse side tables, present only for the elements that have them, and modifier chains are interned by content, so a thousand rows with the same padding and background share one. Two numbers are gated on a reference set of screens, both printed by `ui.memory()` with their breakdown: the core record per element at most 56 bytes, and everything per element, side tables included, at most 160 bytes on average, besides its text, images and the program's own state.
- **No garbage collector.** Memory is managed by reference counting ([10](10-memory.md)): an element, its state and what it owns are freed the moment it leaves the tree, so memory goes down when a screen closes, with no collector's headroom, pauses or peaks.
- **Handles cost nothing until used.** A handle is a value of 16 bytes (the window, the element's index, a generation number that makes a handle to a reused slot `null`, and for a handle that follows identity an entry of the window's table of tracked identities), not an object kept for each element; nothing is allocated for elements that no code asks about. `Modifier.id` adds an entry to the window's table of names only for the elements that have one; `ui.find` by role, label, text or type walks the arena when it is called and keeps no index; overrides are a side table holding only the elements that have one.
- **Only what is seen is built.** Lazy lists, grids and scrolls keep the elements on screen and a margin of one screen; items that leave are recycled. A list of a million rows holds as many elements as one of fifty, plus its data. An item stays built while it is on screen, focused, or the target of a running action, and no longer. A lazy container reads its data through the `LazySource` contract (a count, a key by index and, optionally, an index by key): heights are kept as sums per block of rows, measured only where the user has been, and without an index by key `scrollTo(key)` is a scan, which a lint reports. What survives recycling (changed state and overrides of keyed items, 30.10) is a sparse table with a budget.
- **Images at the size they are shown.** Images are decoded at their displayed size and density, not their file's, shared between the elements that show the same one, and kept in a cache with a budget in bytes. Glyph atlases, text layouts and the GPU's resources have budgets too.
- **Pressure from the system is obeyed.** When the platform reports memory pressure (iOS and Android warnings, Windows and macOS low-memory notifications, the browser's limits), caches are trimmed in a fixed order: off-screen layers and recycled items, then decoded images not on screen, then text layouts and glyphs, before the system has to kill the application.
- **Measured and gated.** The targets are gated like those of 30.3, each in the platform's own measure (physical footprint on macOS, private working set on Windows, proportional set size on Android, resident set size on Linux, peak linear memory on the web, where WebAssembly memory never shrinks and the arena's pages are reused instead): an empty application under 20 MB on the desktop and on Android, and the toolkit's addition under 8 MB over an empty native window using the same GPU interface, the baseline measured beside it; opening and closing a screen 1,000 times ends within 1% of the memory it started with; a lazy list of 1,000,000 rows within 2 MB of one of 100 rows, besides its data. Application tests check memory like anything else: `expect(app.memory).toStayBelow(80_000_000)`, and `app.checkLeaks { open and close a screen }` fails with the elements and objects still alive and what holds them. The inspector shows the arena, the caches and their budgets, live.

## 30.14 What it builds on

| Needs | From |
|---|---|
| `wasm32-web` and JavaScript interop | Phase 7 |
| iOS and Android application targets and the Gradle plugin | Built in Phase 5 with the toolkit's mobile shells |
| GPU access to Metal, Vulkan, Direct3D 12 and WebGPU | Shared with `@Kernel` ([14](14-numerics-and-ai.md)): Metal from Dovy-AI (Phase 5), the others built for the renderer by Dovy-UI (Phase 5) and reused by `@Kernel` in Phase 8 |
| Text shaping, Unicode segmentation, locales | The standard library ([17.4](17-standard-library.md), [17.6](17-standard-library.md)) |
| Fibers on the UI thread, structured concurrency, shareability | [11](11-concurrency.md) |

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
