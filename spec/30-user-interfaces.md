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
- **Tests.** Component tests, run headlessly on the CPU rasterizer without the application, and application tests, which launch the real application on each platform and use it as a person would ([30.12](#3012-testing-component-tests-and-application-tests)).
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

## 30.10 Direct manipulation of any element

Any element on screen can be found and acted on, in one line, from any code of the window, whoever wrote the element and whether or not it is built yet. A declarative description stays the main way to build an interface, but a program is never forced to plan, before an element is built, every way it will ever act on it. That planning is what makes Flutter hard to work with: its tree is hidden behind `build()`, so each action on a widget needs a controller, a `GlobalKey` or a lifted piece of state prepared in advance, and acting on a widget that comes from a package means changing the package's code.

- **Find.** `ui.find(...)` returns handles to the elements on screen, by `byId` (a name given with `Modifier.id("save")`), `byRole`, `byLabel`, `byText`, `byType<T>()`, or a predicate, combined with `and`, `inside` and `near`; the same finders as the tests. `handle.find(...)` searches inside one element. `ref<T>()` gives a typed handle to an element the program builds itself (`TextField(..., ref = field)`).
- **Into every package.** Queries and handles reach through the whole tree of the window, into elements built by other packages, with no cooperation from their authors and no change to their code; a package cannot hide its elements from `ui.find`. Structure is found by semantics, not by a package's own types: what accessibility already requires (a role, a label, the rows and columns of a grid, the items of a list) is what queries read, so an element that fails the accessibility check of `ui.test` is the only kind that cannot be found this way.
- **Act.** Every handle offers the same core: `focus()`, `scrollIntoView()`, `show()` and `hide()`, `enable()` and `disable()`, `click()`, `bounds`, `visible`, `focused`, and `style { }`. Each kind of element adds its own typed actions: `text`, `selection` and `insert(...)` on a text field, `value` on a slider or checkbox, `scrollTo(...)` on a scroll, `play()` and `seek(...)` on an animation, `open()` and `close()` on a menu or panel. A write through a handle to a value bound to state, such as the text of a field bound to `model.title`, writes the state, so the code and the screen never disagree.
- **Children by position or key.** A handle gives its children with `item(index)` and `item(key)`, and a grid's with `cell(row, column)`, each itself a handle (indices count from 0). Acting on a child of a lazy container that is not built, because it is off screen, builds it and scrolls it into view first, in the same frame.
- **Overrides.** A property set on an element that its own code does not expose (`handle.override { opacity = 0.5; padding = 8.dp }`) is a layer above the declared value, kept until `handle.clearOverrides()` or until the element leaves the tree, shown in the inspector and in test reports, and redrawn like any state change.
- **After layout.** `Modifier.onLayout { bounds -> }` and `handle.bounds` give an element's measured size and position. State changed in `onLayout` lays the window out again in the same frame, before anything is drawn, so a program can measure first and adjust after without flicker; layout that does not settle within four passes is reported with the elements involved. A custom layout measures its children with `measure(child, constraints)` and places them with `place(child, x, y)`, with no special object to subclass.
- **Safe by construction.** A handle whose element has left the tree is `null` through `.current`, and a query finds nothing, so acting on something gone is a null check, never a crash. No handle needs disposing. Handles are used on the UI fiber; another fiber acts on the interface through state, as in 30.2.

| Task | In Flutter | In Dovy-UI |
|---|---|---|
| Focus a field when a button is pressed | A `FocusNode` created, kept and disposed in a `State`, passed to the field | `ui.find(byLabel("Title")).first()?.focus()` |
| Put text into a field | A `TextEditingController` kept and disposed, and the cursor reset by hand | `field.current?.insert("…")` |
| Scroll a list to an item | A `ScrollController` and an offset computed by hand; impossible by index for rows of uneven height without another package | `list.current?.item(key = order.id)?.scrollIntoView()` |
| Disable every input of a form | A flag threaded through every widget's constructor | `for f in form.find(byRole(Role.Input)) { f.disable() }` |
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
| Tests | Golden images differ by platform and font; `pumpAndSettle` hangs on endless animations; `integration_test` rebuilds the application for each file, runs inside it and cannot touch system dialogs, the back gesture or the background; no video or trace of a failure; weak on the web | Component tests on one CPU rasterizer with bundled fonts and a virtual clock; application tests that launch the real application on every platform, act through the real input path, wait by themselves, drive the whole device, build once per run and leave a video and trace on failure ([30.12](#3012-testing-component-tests-and-application-tests)) | `dovy test`, `dovy test --app` |
| Accessibility | Semantics added by hand; off by default on the web | Every component carries its semantics; the web's semantic layer is always on (30.7) | Lint, `ui.test` |
| The web | A canvas without find, selection, indexing or links | The semantic DOM layer and prerendering (30.7) | `ui.test`, size budget |
| Size | Several megabytes for an empty application; slow first load on the web | The size and start-up targets of 30.3, gated | Performance gates |
| Memory | Widget, element, render and semantics trees as objects on a collected heap, with headroom for the collector; images decoded at full size | One flat tree per window with semantics in it, reference counting, handles of 16 bytes that cost nothing until used, images at their shown size, caches with budgets trimmed under pressure, memory targets gated and leaks found by tests ([30.13](#3013-memory)) | Performance gates, `app.checkLeaks` |
| Desktop | Several windows, menus and the tray came late or through plugins | Several windows, menus, the tray and drag and drop are part of the desktop shells from the first stage | Platform shells |
| Gestures and scrolling | Gesture-arena conflicts; nested scrolling through slivers and `NestedScrollView` | One scroll model in which nested scrolls hand over to each other by default; collapsing headers are a parameter of `Scroll`; gesture priority is declared (`Modifier.gesturePriority`) | Runtime, `ui.test` |
| Animation | `AnimationController`, `Tween`, `Ticker` and mixins for anything not implicit | `animate(value, spec)` on state, and `Timeline` for sequences; nothing to dispose | Runtime |

## 30.12 Testing: component tests and application tests

Dovy-UI has two kinds of interface tests, with one API between them. **Component tests** check a part of the interface without running the application; **application tests** build and launch the real application and use it as a person would, then check what it shows. Both find elements and act on them with the finders and handles of [30.10](#3010-direct-manipulation-of-any-element), so a step written in one reads the same in the other, and so does the code that drives the interface at run time.

### Component tests

`render { }` builds components in the test's own process, with no window and no application: headless, on the CPU rasterizer, with the fake clock of [19.7](19-testing.md#197-mocks-stubs-spies-and-fakes), in milliseconds each. They run with `dovy test` beside the unit tests and check behaviour, semantics, focus order (30.9), golden images (identical on every machine: one rasterizer, bundled fonts), accessibility, every size class and 200% text size.

```kotlin dovy
import ui.test.*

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
import ui.test.*

test "a new user signs up and sees the welcome screen" {
    let app = launch(fakes = [test.http, test.clock])          // the real application, in its own process
    test.http.on(Post, "https://api.example.com/users").returns(201, json)

    app.find(byLabel("Sign up")).click()
    app.find(byLabel("Email")).type("ada@example.com")
    app.find(byLabel("Password")).type("correct horse battery")
    app.keyboard.press(Key.Enter)

    app.device.allowPermission(Permission.Notifications)      // the system's own dialog
    expect(app.find(byRole(Role.Heading))).toHaveText("Welcome, Ada")
    expect(app).toMatchGolden("welcome.png", mask = [byRole(Role.Image)])
}
```

- **Like a person, through the real stack.** Clicks, taps, swipes, drags, scrolls, keys and text reach the application through the platform's own input path (the window system on the desktop, the simulator or the device's input on iOS and Android, real browser events on the web), not by calling handlers, so the shell, hit testing, gestures, input methods, the renderer and accessibility are all exercised. Text is typed key by key, or through the input method for composed scripts.
- **Waiting is built in.** Every action waits until its target is on screen, enabled, not moving and the topmost element at the point it will touch; every `expect` retries until it holds or the test's time limit passes. Tests have no sleeps and nothing like Flutter's `pumpAndSettle`, which hangs on any endless animation.
- **The whole device.** `app.device` drives what lies outside the application: system permission dialogs, notifications, the share sheet and file pickers, the back button and gesture, sending the application to the background and back, killing and restoring it, rotation, dark mode, text size, locale, the network going away, deep links, the clipboard and biometric prompts (simulated where the platform has a simulator). Flutter's `integration_test` runs inside the application and cannot touch any of these without another tool.
- **Fakes or the real world.** `launch(fakes = ...)` starts the application with the fakes of 19.7 (HTTP, clock, file system, database, network, environment) controlled from the test; without them it talks to whatever its configuration names, such as a staging server.
- **Checks.** Semantics and text, element state, golden images of the window with masks for what changes, an accessibility audit of every screen the test visits (`expect(app).toBeAccessible()`, and always with `--audit`), frame times (`app.measureFrames { scroll... }` with `toHaveP95Below(8.3.ms)`), application logs, and that the application did not crash or log an error.
- **Every platform from one test.** `--platform` chooses macOS, Windows, Linux, the web (`--browser chromium`, `firefox`, `webkit` or `all`), the iOS simulator, an Android emulator, or a connected device by name (`--device "Pixel 9"`); `--platform all` runs the same test on each. On Linux continuous integration machines `dovy` brings its own headless compositor and GPU-less rendering, so no display is needed. `@When` skips a test on a platform.
- **Fast enough to run often.** The application is built once per run, not once per test file as Flutter does; each test gets a fresh application state through a reset over the connection instead of a new process, unless it asks for one with `launch(fresh = true)`. Tests run in parallel, one application instance each, and split across machines with `--shard 2/8`. `dovy test --app --watch` keeps the application running and reruns the tests after each change, with live reload (30.8).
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
| `pump()`, `pump(duration)`, `pumpAndSettle()` | Waiting by default; for exact animation tests, `screen.frame()` and `screen.advance(300.ms)` step the clock frame by frame; nothing waits for "settled" |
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

- **One tree, stored flat.** A window's elements live in an arena owned by the window, one record per element in structure-of-arrays form (kind, parent, first child, next sibling, layout box, flags, a slot for state), addressed by index, with no object and no pointer per element. Layout results, semantics (role, label, value, the row and column of a cell) and the display list live beside it in the same arena, so there is no second or third tree. The target is 64 bytes on average per element on screen, besides its text, images and the program's own state.
- **No garbage collector.** Memory is managed by reference counting ([10](10-memory.md)): an element, its state and what it owns are freed the moment it leaves the tree, so memory goes down when a screen closes, with no collector's headroom, pauses or peaks.
- **Handles cost nothing until used.** A handle is a value of 16 bytes (the window, the element's index and a generation number that makes a handle to a reused slot `null`), not an object kept for each element; nothing is allocated for elements that no code asks about. `Modifier.id` adds an entry to the window's table of names only for the elements that have one; `ui.find` by role, label, text or type walks the arena when it is called and keeps no index; overrides are a side table holding only the elements that have one.
- **Only what is seen is built.** Lazy lists, grids and scrolls keep the elements on screen and a margin of one screen; items that leave are recycled. A list of a million rows holds as many elements as one of fifty, plus its data. Acting on an item that is not built (30.10) builds it for that frame only.
- **Images at the size they are shown.** Images are decoded at their displayed size and density, not their file's, shared between the elements that show the same one, and kept in a cache with a budget in bytes. Glyph atlases, text layouts and the GPU's resources have budgets too.
- **Pressure from the system is obeyed.** When the platform reports memory pressure (iOS and Android warnings, Windows and macOS low-memory notifications, the browser's limits), caches are trimmed in a fixed order: off-screen layers and recycled items, then decoded images not on screen, then text layouts and glyphs, before the system has to kill the application.
- **Measured and gated.** The targets are gated like those of 30.3: an empty application under 20 MB resident on the desktop and on Android; opening and closing a screen 1,000 times ends within 1% of the memory it started with; a lazy list of 1,000,000 rows within 2 MB of one of 100 rows, besides its data. Application tests check memory like anything else: `expect(app.memory).toStayBelow(80.mb)`, and `app.checkLeaks { open and close a screen }` fails with the elements and objects still alive and what holds them. The inspector shows the arena, the caches and their budgets, live.

## 30.14 What it builds on

| Needs | From |
|---|---|
| `wasm32-web` and JavaScript interop | Phase 7 |
| iOS and Android application targets and the Gradle plugin | Built in Phase 5 with the toolkit's mobile shells |
| GPU access to Metal, Vulkan, Direct3D 12 and WebGPU | Shared with `@Kernel` ([14](14-numerics-and-ai.md)): Metal from Dovy-AI (Phase 5), the others built for the renderer by Dovy-UI (Phase 5) and reused by `@Kernel` in Phase 8 |
| Text shaping, Unicode segmentation, locales | The standard library ([17.4](17-standard-library.md), [17.6](17-standard-library.md)) |
| Fibers on the UI thread, structured concurrency, shareability | [11](11-concurrency.md) |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
