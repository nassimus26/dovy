# User interfaces: Dovy-UI

> **Under development.** Dovy-UI is specified ([chapter 30](../spec/30-user-interfaces.md)) and is built in Phase 10 of the roadmap: the desktop and the web first, then iOS and Android. The examples on this page show the toolkit as it is designed; they do not compile yet.

Dovy-UI is the `ui` package: one toolkit for macOS, Windows, Linux, the web, iOS and Android. It lays out and draws the interface itself on the GPU (Metal, Direct3D 12, Vulkan, WebGPU), so an application looks and behaves the same everywhere, while what users expect from their system stays native: text input, the clipboard, menus, accessibility, dark mode and text size. The [Dovy-UI tutorial](../tutorials/14-user-interfaces.md) walks through a first application.

This guide covers the model (components, state, effects), layout on every device, lists, data loading with fibers, theming and animation, the web, testing and tooling, and the design choices behind them.

## The principles

| Principle | What it means for your code |
|---|---|
| One toolkit, one look | An interface is written once and drawn the same on every platform; no per-platform widget differences leak in |
| Native where the platform is the product | Text input methods, clipboard, drag and drop, file dialogs, notifications, the macOS menu bar, `Cmd` or `Ctrl` shortcuts, scrolling physics, accessibility and system settings are the system's own |
| Responsive by construction | Layout works from the space a component is given, not from the screen |
| Fine-grained reactivity | A change redraws only what reads the changed state; there is no virtual tree to diff |
| Compiled ahead of time | Components are ordinary Dovy functions; development builds reload changed functions into the running program |
| Accessible by default | Every component carries a role, label, value and actions; a component without a label is a lint warning |

## Components and state

A component is a function marked `@View`. It describes what to show; Dovy-UI calls it again when the state it read changes.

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

| Tool | Does |
|---|---|
| `state(v)` | A value kept at this place in the tree across calls, read and written through `.value` |
| `derived { ... }` | A value computed from other state, recomputed only when they change |
| A `shared class` model or a `Signal` | Application state outside the tree, observed by any number of components and changed by other fibers |
| `onAppear { }`, `onChange(of = x) { }` | Work when a component appears, or when a value changes |
| `task { }` | A fiber tied to the component: cancelled when it leaves the screen |

A form with validation, derived state and a submit that runs on a fiber:

```kotlin dovy preview
@View
fun SignUpForm(api: Accounts) {
    let email = state("")
    let password = state("")
    let sending = state(false)
    let error = state<String?>(null)
    let valid = derived { validation.isEmail(email.value) and password.value.charCount() >= 12 }

    Column(gap = 12.dp, padding = 24.dp) {
        TextField("Email", email, keyboard = Keyboard.Email)
        SecureField("Password", password, hint = "At least 12 characters")
        if error.value != null {
            Text(error.value ?? "", style = Type.body, color = Tokens.error)
        }
        Button("Create account", enabled = valid.value and not sending.value) {
            sending.value = true
            task {                                    // cancelled if the form closes
                match api.signUp(email.value, password.value) {
                    Ok(_) -> navigate(Route.Welcome)
                    Err(e) -> error.value = e.message
                }
                sending.value = false
            }
        }
    }
}
```

## Data from other fibers

Components run on one fiber pinned to the platform's UI thread. Loading and saving happen on other fibers, which change what the interface shows through a `shared class` model or a channel. The compiler's shareability checks ([Concurrency](09-concurrency.md)) apply: a plain object cannot be reached from another fiber, so a race with the interface does not compile.

```kotlin dovy preview
shared class Inbox(client: MailClient) {
    var messages: List<Message> = []
    var loading = false

    pub fun refresh() {
        setLoading(true)
        let fresh = client.fetch() ?? []         // slow: runs outside the lock
        replace(fresh)
    }

    fun setLoading(v: Bool) { loading = v }
    fun replace(list: List<Message>) {
        messages = list
        loading = false
    }
}

@View
fun InboxScreen(inbox: Inbox) {
    task { inbox.refresh() }                      // starts when the screen appears
    if inbox.loading {
        Spinner()
    }
    LazyColumn(inbox.messages, key = { it.id }) { m ->
        MessageRow(m)
    }
}
```

`LazyColumn`, `LazyRow` and `LazyGrid` build only the items on screen, keyed by an identity you give, so a list of a million rows scrolls as fast as one of ten.

## Layout on every device

`Row`, `Column`, `Stack`, `Grid` (named areas, fractions, `auto` tracks), `Flow` (wrapping), `Scroll` and `Split` lay components out, much as flexbox and CSS grid do. Lengths are in `dp`, independent of the screen's density, and text sizes in `sp`, which follow the user's setting.

`Adaptive` chooses a layout by the width class of the space a component is given: `Compact` (under 600 dp), `Medium` (600 to 840) or `Expanded` (840 and over). Because it reads its own space, not the screen, the same component works on a phone, in a side panel or in a split view:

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

Device facts are state too: orientation, safe areas (notches, the keyboard), the pointer kind (touch, mouse, pen), hover and the window size. The standard components adapt by themselves: navigation becomes a bottom bar, a rail or a drawer; dialogs become sheets on narrow screens; menus become bottom sheets under touch; tables become lists of cards; touch targets grow to 48 dp; right-to-left languages mirror the layout.

## Themes and animation

A `Theme` holds colors, a type scale, shapes, spacing and motion as typed tokens; components read tokens, never raw values, so a theme change restyles the whole application. Light, dark and high-contrast variants follow the system unless the application chooses. `ui.theme.cupertino` and `ui.theme.material` give platform-flavored themes without changing components.

```kotlin dovy preview
let brand = Theme.light.copy(
    colors = Theme.light.colors.copy(primary = Color.hex("#3355FF")),
    shapes = Shapes(corner = 12.dp),
)

fun main() = ui.run(Window("Shop", theme = brand) { App() })

@View
fun Badge(count: Int) {
    let scale = animate(if count > 0 { 1.0 } else { 0.0 }, Spring.bouncy)   // respects reduced motion
    Text("$count", modifier = Modifier.scale(scale.value).background(Tokens.primary))
}
```

## Building for each device

| Device | Target | Drawing | Accessibility |
|---|---|---|---|
| macOS | the native targets | Metal | NSAccessibility |
| Windows | the native targets | Direct3D 12 | UI Automation |
| Linux | the native targets | Vulkan (Wayland, X11 fallback) | AT-SPI |
| The web | `--target wasm32-web` | WebGPU in a canvas, WebGL 2 fallback | ARIA through a semantic DOM layer |
| iOS | the iOS application target | Metal | UIAccessibility |
| Android | the Gradle plugin | Vulkan | Android accessibility |

Embedding goes both ways: a Dovy-UI view can sit inside a native application, and a native view, such as a map or a web view, inside a Dovy-UI tree.

### The web

On the web the application compiles to WebAssembly and draws into a canvas with the same renderer as everywhere else. A **semantic DOM layer** of transparent HTML elements mirrors what is on screen, so screen readers, browser find, links and keyboard navigation work, and real `<input>` elements under focused fields give input methods, autofill and the mobile keyboard. `dovy build --target wasm32-web --prerender` emits static HTML of the first frame for search engines and fast first paint, which the application then takes over.

## Testing and tools

```kotlin dovy preview
import ui.test.*

test "the counter cannot go below zero" {
    let screen = render { Counter(start = 1) }
    screen.byLabel("−").click()
    assert screen.byRole(Role.Text).text == "0"
    assert not screen.byLabel("−").enabled
    screen.matchesGolden("counter-zero.png")       // same pixels on every platform
}
```

- **`ui.test`** drives components headlessly on the CPU rasterizer: find by semantics, click, type, scroll, and wait on the test clock. Golden images are compared per pixel, identically on every platform. Accessibility checks (labels, contrast, target sizes) and layouts at every size class and at 200% text size run with `dovy test`.
- **Live reload** reloads changed component functions into the running application, keeping its state.
- **Previews:** a function marked `@Preview` renders in the IDE at chosen size classes, themes, text sizes and locales, side by side.
- **Inspector:** `dovy dap` shows the component tree, each component's state, layout bounds, redraw counts and the frame timeline.

## Performance targets

Gated like the compiler's other performance targets: 120 frames a second while scrolling a long list on a mid-range phone; first frame within 100 ms of start on desktop; a desktop application of moderate size under 15 MB; on the web, the runtime and toolkit under 1.5 MB compressed.

## Why draw everything, and why WebAssembly on the web

Translating to each platform's own widgets would let their differences leak into every application, and rendering through the browser's DOM would make the web the one platform that looks and measures text differently. Drawing everything with one GPU renderer gives the same layout, text and pixels everywhere, tested once; the costs (a semantic layer for accessibility, prerendering for search engines, a download budget) are paid by the toolkit rather than left to each application. The comparison is in [chapter 30.7 of the specification](../spec/30-user-interfaces.md#307-the-web).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
