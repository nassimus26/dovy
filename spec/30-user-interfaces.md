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

## 30.9 Focus and the keyboard

Keyboard focus is where cross-platform toolkits most often fail their users: in Flutter, focus order is computed from the positions of widgets on screen (`ReadingOrderTraversalPolicy`), so it moves when layout, text direction, scrolling or an animation changes; an explicit `OrderedTraversalPolicy` holds only inside its own `FocusTraversalGroup`; every focusable widget needs a `FocusNode` object that the program must create, keep and dispose; and focus is lost or sent to the root when a widget is rebuilt with another key. Dovy-UI makes focus a property of the tree, decided by rules a reader can apply by hand:

- **One order, written, never guessed.** The Tab order is the order in which focusable components appear in the tree, which is the order of the source. Positions on screen never change it: layout, right-to-left, scrolling, transforms and animation leave it as it is. `Shift+Tab` walks the same order backwards.
- **Groups are units.** `FocusGroup { }` makes its content one stop of the enclosing order: Tab enters the group, visits every member, then leaves. Inside a group, `Modifier.focusOrder(n)` reorders members; the numbers are local to the group, never compared with numbers in other groups, and two members with the same number, or a number given to only some members, is a compile error when the numbers are constants and a diagnostic of the inspector and `ui.test` otherwise.
- **Arrow keys follow structure.** Directional navigation (arrow keys, a TV remote's D-pad, a game controller) moves by the structure that holds the focused component: left and right in a `Row` or `LazyRow`, up and down in a `Column` or `LazyColumn`, by row and column index in a `Grid` or `LazyGrid`, and out to the enclosing container at an edge. Geometry is used only inside `FocusGroup(directional = Directional.Spatial)`, chosen by the program, and then with fixed tie-breaks: overlap on the axis first, then distance, then tree order.
- **Focus belongs to identity, not to an object.** There is no focus node to create or dispose. Focus is held by a component's identity (its place in the tree, or its key in a lazy list), so it survives a redraw, a reordering of the list and a move between containers with the same key. `focused()` is state that a component reads; `Modifier.focusable()` and the standard input components are focusable without any setup.
- **Focus always lands somewhere defined.** When the focused component leaves the tree, focus moves to the next member of its group, else the previous, else the group's own container; never to nowhere, and never silently to the window. A focused component scrolled out of view by the keyboard is scrolled back into view with the theme's margin; a lazy list keeps the focused item built even while it is off screen.
- **Modal surfaces trap focus and give it back.** `Dialog`, `Sheet`, `Menu` and `Popover` are focus traps: Tab cycles inside them, and focus cannot reach what is behind them. When they close, focus returns to the component that opened them, or to its successor if it is gone.
- **Autofocus is decided once, after layout.** `Modifier.autofocus()` takes effect in the frame the component first appears, after layout and before drawing, so there is no race with the first frame. Two `autofocus` components in one window or trap are a lint warning, and the first in tree order wins.
- **One order for the keyboard and for assistive technology.** The screen reader's reading order is the same tree order as the Tab order, so the two never disagree; `FocusGroup` and `focusOrder` move both together.
- **A focus ring when the keyboard is used.** The theme draws a visible focus indicator for keyboard focus (a token, with a contrast check in `ui.test`) and hides it while the pointer or touch is used, as the platforms do.
- **Shortcuts are commands.** A `Command` has a name, keys per platform (`Mod+S` is `Cmd+S` on Apple systems and `Ctrl+S` elsewhere), an `enabled` state and an action. A component declares its commands with `commands { }`; a key press is resolved from the focused component up to the window, and the first enabled command handles it. The menu bar on macOS and context menus are built from the same commands. Two commands bound to the same keys at the same level are reported by the inspector and failed by `ui.test`. There is no separate layer of intents and actions to wire.
- **Testable.** `ui.test` gives `tabOrder()` (the list of components Tab visits, by role and label), `pressTab()`, `pressArrow(dir)` and `focused()`; the inspector draws the order as numbers over the window.

```kotlin dovy
@View
fun Login(model: LoginForm) = Column(gap = 12.dp) {
    TextField(model.user, label = "User", modifier = Modifier.autofocus())
    SecureField(model.password, label = "Password")
    Row(gap = 8.dp) {
        FocusGroup {                                              // one stop: Tab visits Sign in, then Cancel
            Button("Cancel", modifier = Modifier.focusOrder(2)) { model.cancel() }
            Button("Sign in", modifier = Modifier.focusOrder(1)) { model.submit() }
        }
    }
    commands {
        Command("Sign in", keys = [Key.Enter], enabled = model.valid) { model.submit() }
    }
}

test "login tab order" {
    let ui = render { Login(LoginForm()) }
    assert(ui.tabOrder().labels() == ["User", "Password", "Sign in", "Cancel"])
}
```

## 30.10 Reaching components directly

A declarative description stays the main way to build an interface, but a program is never forced to reshape its state to do something simple to one component on screen. Flutter offers no way to find a widget and act on it: each action needs a controller, a `GlobalKey` or a lifted piece of state, planned before the widget is built. Dovy-UI adds direct tools:

- **Handles.** `let field = ref<TextField>()` and `TextField(..., ref = field)` give a typed handle to the component while it is in the tree. A handle offers the component's actions and facts: `focus()`, `selectAll()`, `scrollTo(key)`, `play()` and `bounds`, `visible`, `focused`. A handle whose component has left the tree is `null` through `field.current`, so using a stale handle is a null check, never a crash. No handle needs disposing.
- **Queries.** `ui.find(...)`, with the same finders as the tests (`byId`, `byRole`, `byLabel`, `byType<T>()`), returns handles to the components on screen, from any component of the window. A component is given a stable name with `Modifier.id("save")`.
- **Containers reach their children by position or key.** A handle to a `Grid` or `LazyGrid` gives `cell(row, column)`, a handle to a `Row`, `Column` or lazy list gives `item(index)` and `item(key)`, each itself a handle (indices count from 0). Acting on a child of a lazy container that is not built, because it is off screen, builds it and scrolls it into view first, in the same frame, so `focus()` on any cell works without the program knowing whether it was on screen.
- **Components written by others are reachable too.** Handles, queries and overrides work through the whole tree of the window, into components that come from other packages, with no cooperation from their authors and no change to their code: a package cannot hide its components from `ui.find`. Structure is found by semantics, not by the package's own types: every component that presents rows and columns, whatever it is built from, carries the grid semantics that accessibility requires (`Role.Grid`, with the row and column of each cell), so `cell(row, column)` works on a data grid from any package as on Dovy-UI's own `LazyGrid`, and `item(index)` on anything with list semantics. A component that draws a grid but does not declare its rows and columns fails the accessibility check of `ui.test`, so the packages that pass it can all be driven this way. `handle.find(...)` searches inside one component only.
- **Overrides.** `handle.override { opacity = 0.5; enabled = false }` sets properties on a component on screen without touching the code that describes it. An override is a layer above the declared value, kept until `handle.clearOverrides()` or until the component leaves the tree, shown in the inspector, and redrawn like any state change.
- **After layout.** `Modifier.onLayout { bounds -> }` and `handle.bounds` give a component's measured size and position. State changed in `onLayout` lays the window out again in the same frame, before anything is drawn, so a program can measure first and adjust after without flicker; layout that does not settle within four passes is reported with the components involved. A custom layout measures its children with `measure(child, constraints)` and places them with `place(child, x, y)`, with no special object to subclass.

Moving the focus to the third row of the second column of a grid when a button is pressed is one line, whether that cell is on screen or not. In Flutter it takes a `FocusNode` for every cell, created and disposed in a `State`, passed to each cell as it is built, and, in a lazy `GridView`, a scroll to the cell's offset, computed by hand, before `requestFocus` can work, since a cell that is not built has no node:

```kotlin dovy
@View
fun Sheet(model: Table) {
    let grid = ref<LazyGrid>()
    Column {
        Button("Go to row 3, column 2") { grid.current?.cell(row = 2, column = 1)?.focus() }
        LazyGrid(model.rows, columns = model.columns.count, ref = grid,
                 modifier = Modifier.id("sheet")) { row, column ->
            Cell(model.at(row, column))
        }
    }
}
```

The same works from anywhere in the window by name: `ui.find(byId("sheet")).first()?.cell(row = 2, column = 1)?.focus()`. And it works on a grid the program did not write, such as the `DataGrid` of another package, found by its role: `ui.find(byRole(Role.Grid)).first()?.cell(row = 2, column = 1)?.focus()`. In Flutter the only way is to change the package's code to add the focus nodes.

## 30.11 What Dovy-UI rules out

Dovy-UI is designed against the failures that make Flutter hard to use. Each rule below is part of the toolkit, and each has the check that keeps it: the compiler, the runtime, `ui.test` or the inspector.

| Area | The failure in Flutter | The rule in Dovy-UI | Kept by |
|---|---|---|---|
| Focus | Order computed from geometry; explicit order holds only inside its group; focus jumps or is lost on rebuild | [30.9](#309-focus-and-the-keyboard): tree order, local numbering in groups, structural arrow keys, focus held by identity, defined fallbacks | Compiler, `ui.test` `tabOrder()`, inspector |
| Learning curve | Widgets, elements, render objects, `BuildContext`, keys, slivers, controllers and mixins all needed early | Three ideas carry an application: `@View` functions, state, and modifiers; nothing else is required until a program needs it | The tutorial path of [the guide](../docs/19-user-interfaces.md) |
| Imperative access | No way to find a widget and change it; everything planned before the build; a widget from a package can only be changed by changing the package | Handles, queries, overrides and after-layout reads, into components from any package, found by their semantics ([30.10](#3010-reaching-components-directly)) | Runtime |
| Nesting | Padding, alignment, size and decoration are wrapper widgets, so a few lines of design become deep trees | Padding, size, alignment, background, border, clip and transforms are modifiers or parameters of the component they style | API design |
| Layout errors | "RenderFlex overflowed", "unbounded height", "Incorrect use of ParentDataWidget": found at run time, as a red screen | Child modifiers are typed by their parent (`weight` exists only in a `Row` or `Column`), so misuse does not compile; an unbounded child in a scroll is a compile error where the types show it, and otherwise a diagnostic naming the component path and the fix, while the frame still draws (clipped, with a marker in development builds) | Compiler, runtime diagnostics |
| Measuring | Getting a widget's size needs keys and post-frame callbacks; intrinsic sizes are slow (`IntrinsicHeight`) | `onLayout`, `handle.bounds` and `measure` in custom layouts; intrinsic sizes are cached with the layout | Runtime |
| State management | No official answer: Provider, Riverpod, Bloc, GetX, MobX, Redux; `setState` rebuilds whole subtrees | One built-in model: `state`, `derived`, `shared class` models and signals, updating only the readers of a change | Language and runtime |
| `BuildContext` | Unsafe lookups of deactivated ancestors, contexts used after an `await`, `of(context)` finding nothing | No context object. Ambient values (`theme`, `locale`, an injected service) are read with `ambient<T>()`, checked at compile time against what encloses the component, or given a default | Compiler |
| Lifecycle | `TextEditingController`, `AnimationController`, `ScrollController`, `FocusNode` and subscriptions must be disposed by hand; `setState` after `dispose` | Resources created in a component are owned by it and released when it leaves the tree; `task` fibers are cancelled with it, so no code runs against a removed component | Ownership and structured concurrency (11) |
| Lists and keys | State jumps between rows without keys; `GlobalKey` misuse; no scroll to an index; lists of uneven rows jump when scrolled back | Lazy lists require a key (a compile error without one); `scrollTo(key)`; positions anchored to a key, so rows that change height above the view do not move it | Compiler, runtime |
| Navigation | Navigator 1.0 and 2.0 (Router) side by side, third-party routers, deep links and the web address bar handled apart | One typed router: routes are an `enum` or data classes with typed parameters, the back stack is state, deep links, the address bar on the web and the system back gesture (predictive back on Android) map to the same routes | Compiler, `ui.test` |
| Forms | `Form`, `FormField` and `GlobalKey<FormState>` to validate | A form binds to a data class; its validation annotations (`@Range`, `@Length`, `@Pattern`, `@Email` of 24.1) show errors under each field and gate submission | Compiler |
| Async views | `FutureBuilder` restarts its future on every rebuild; `StreamBuilder` loses state | `load(key) { }` runs once per key and gives `Loading`, `Ready(v)` or `Failed(e)` as state; a `Signal` or channel is read as state | Runtime |
| Text input | Cursor jumps when the controller is set; input methods for Chinese, Japanese and Korean break on the desktop and the web; the keyboard covers fields | The text, selection and composition are one value, set together; text input goes through the platform's own text services (30.6, 30.7); the keyboard is a safe area, and the focused field is kept above it | `ui.test` with recorded input-method sessions |
| Platform look | Cupertino widgets trail iOS releases; scrolling, selection handles and context menus feel foreign | One own design system, versioned; scrolling physics, selection handles, context menus, text services and shortcuts come from the platform shell (30.1) | Platform shells |
| Native calls | Platform channels with string method names, encoding of every value, asynchronous only; Pigeon to type them | Direct typed calls to C, Objective-C and Swift through the C ABI, Java and Kotlin through the Java bridge (15.5), synchronous when the API is | Compiler |
| Plugins | Per-platform plugins of uneven quality, missing on some platforms, abandoned | The common platform services (files, camera, location, notifications, sensors, secure storage, sharing, purchases, biometrics) are part of the `ui` packages, tested on every platform; calling one that a target lacks is a compile error there, not a failure at run time | Compiler, platform test matrix |
| Native views | Platform views (maps, web views) cost frame rate and composition bugs | Native views are composited as platform layers above and below the GPU surface, with the frame-rate target measured with one on screen | Performance gates (27) |
| Jank | Shaders compiled at run time on first use (Skia), and later the new renderer's driver problems on Android | Every GPU pipeline the renderer uses is compiled at build time; no shader is compiled while the application runs | Renderer, performance gates |
| Heavy work | One isolate for the interface; other isolates share no memory, so results are copied | Fibers on every core with shared memory, checked for races by the compiler (11.5); work leaves the UI thread with `task` | Compiler |
| Code generation | `build_runner` for JSON, immutable classes and routers: slow and separate from the compiler; macros were dropped | Reflection and annotations at compile time are part of the language (chapter 13); nothing runs beside the compiler | Compiler |
| Reload | Hot reload misses changes to `initState`, enums, generics and static fields; hot restart loses state | Reload at the level of each changed function, keeping state; a change that cannot keep state says which state it reset | Live reload (30.8) |
| Errors | Long stack traces through framework internals | Errors name the user's component path and source line first, framework frames folded | Runtime, inspector |
| Upgrades | Breaking changes and deprecations each release; Material 3 changed every application's look; Gradle, Kotlin and CocoaPods versions in conflict | The design system is versioned: an upgrade never changes the look unless the application moves to the new version; one build tool, `dovy`, with pinned toolchains; the Gradle plugin is for Android Studio only | Golden tests, release policy |
| Tests | Golden images differ by platform and font; `pumpAndSettle` times out with endless animations | One CPU rasterizer with bundled fonts, so golden images are the same on every machine; a virtual clock that advances animations by the test, not by time | `ui.test` |
| Accessibility | Semantics added by hand; off by default on the web | Every component carries its semantics; the web's semantic layer is always on (30.7) | Lint, `ui.test` |
| The web | A canvas without find, selection, indexing or links | The semantic DOM layer and prerendering (30.7) | `ui.test`, size budget |
| Size | Several megabytes for an empty application; slow first load on the web | The size and start-up targets of 30.3, gated | Performance gates |
| Desktop | Several windows, menus and the tray came late or through plugins | Several windows, menus, the tray and drag and drop are part of the desktop shells from the first stage | Platform shells |
| Gestures and scrolling | Gesture-arena conflicts; nested scrolling through slivers and `NestedScrollView` | One scroll model in which nested scrolls hand over to each other by default; collapsing headers are a parameter of `Scroll`; gesture priority is declared (`Modifier.gesturePriority`) | Runtime, `ui.test` |
| Animation | `AnimationController`, `Tween`, `Ticker` and mixins for anything not implicit | `animate(value, spec)` on state, and `Timeline` for sequences; nothing to dispose | Runtime |

## 30.12 What it builds on

| Needs | From |
|---|---|
| `wasm32-web` and JavaScript interop | Phase 7 |
| iOS and Android application targets and the Gradle plugin | Built in Phase 5 with the toolkit's mobile shells |
| GPU access to Metal, Vulkan, Direct3D 12 and WebGPU | Shared with `@Kernel` ([14](14-numerics-and-ai.md)): Metal from Dovy-AI (Phase 5), the others built for the renderer by Dovy-UI (Phase 5) and reused by `@Kernel` in Phase 8 |
| Text shaping, Unicode segmentation, locales | The standard library ([17.4](17-standard-library.md), [17.6](17-standard-library.md)) |
| Fibers on the UI thread, structured concurrency, shareability | [11](11-concurrency.md) |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
