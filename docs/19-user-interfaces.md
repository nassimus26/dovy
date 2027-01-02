# User interfaces: Dovy-UI

> **Status.** Dovy-UI runs today on Linux (X11) and Windows, drawn by its own rasterizer with its own fonts, and every example on this page is built and tested by the documentation's tests. GPU rendering, Wayland, macOS, the web, iOS and Android are next; [what is done and what is next](../products/ui/docs/status.md) is kept current.

Dovy-UI is the `ui` package: one toolkit for the desktop, the web and phones. It lays out and draws the interface itself, so an application looks and behaves the same everywhere, while what users expect from their system stays native: text input and input methods, the clipboard, the keyboard, the screen's scale, accessibility and dark mode. The [Dovy-UI tutorial](../tutorials/14-user-interfaces.md) walks through a first application; the [Dovy-UI guides](../products/ui/docs/README.md) go into each part.

This guide covers the model (components, state, effects), work that loads data, layout on every device, themes, testing, and the design choices behind them.

## The principles

| Principle | What it means for your code |
|---|---|
| One toolkit, one look | An interface is written once and drawn the same on every platform; no per-platform widget differences leak in |
| Native where the platform is the product | Text input methods, the clipboard, shortcuts with `Cmd` or `Ctrl`, the screen's scale, accessibility and system settings are the system's own |
| Responsive by construction | Layout works from the space a component is given, not from the screen |
| Fine-grained reactivity | A change runs again only the components that read the changed state; there is no virtual tree to diff |
| Compiled ahead of time | Components are ordinary Dovy functions, checked by the compiler; every `@View` function is also a type, for `byType<T>()` |
| Accessible by default | Every component carries a role, a label, a value and its keys; the accessibility audit runs in `dovy test` |

## A project

`dovy add ui` adds Dovy-UI to a project. To build against its sources instead, clone the Dovy repository next to the project (`git clone https://github.com/nassimus26/dovy`) and name the package by path:

```toml
# file: mail/dovy.toml
[package]
name = "mail"
version = "0.1.0"
edition = "2027"

[dependencies]
ui = { path = "../dovy/products/ui/core" }
```

## Components and state

A component is a function marked `@View`. It describes what to show; Dovy-UI calls it again when the state it read changes.

```kotlin dovy
// file: mail/src/main.dovy
import dovy.ui.*
import dovy.fs

@View
fun Counter(start: Int = 0) {
    let count = state(start)
    Row(gap = 8.dp, align = Align.Center) {
        Button("−", enabled = count.value > 0) { count.value -= 1 }
        Text("${count.value}", style = Type.Title)
        Button("+") { count.value += 1 }
    }
}

fun main(): Result<Unit> {
    for (name, width) in [("phone", 400), ("tablet", 700), ("desktop", 1000)] {
        let screen = render(width = f32(width), height = 420) {
            Mail(state(sampleMail()))
        }
        fs.writeBytes("$name.png", screen.image().png())?
    }
    let dark = render(width = 1000, height = 420) {
        Mail(state(sampleMail()))
    }
    dark.window.setTheme(Theme.dark)
    fs.writeBytes("dark.png", dark.image().png())?
    print("wrote phone.png, tablet.png, desktop.png and dark.png")
    return Ok(())
}
```

`main` draws the application at three widths and in the dark theme, into images, without a window: the same pixels on every system. In a window, `uishell.run("Mail", width = 1000, height = 420) { ... }` from the shell of the system (`products/ui/shell-linux` or `products/ui/shell-windows`) shows it instead.

| Tool | Does |
|---|---|
| `state(v)` | A value kept at this place in the tree across runs, read and written through `.value`; `.peek()` reads it without depending on it |
| `derived { ... }` | A value computed from other state, computed again only when they change |
| `onAppear { }`, `onChange(of = x) { }`, `onDispose { }` | Work when a component appears, when a value changes, or when it leaves |
| `task { }` | Work tied to the component, run between frames and dropped if the component leaves first |
| `provide(value) { }`, `ambient<T>()` | A value for everything inside, such as the theme, read where it is needed |

A form with validation, derived state and an error shown as an alert:

```kotlin dovy
// file: mail/src/signup.dovy
import dovy.ui.*
import dovy.validation

internal value Taken(email: String) : Error {
    get message = "$email already has an account"
}

internal class Accounts(var emails: List<String> = []) {
    internal fun signUp(email: String): Result<Unit, Taken> {
        if emails.contains(email) {
            return Err(Taken(email))
        }
        emails.add(email)
        return Ok(())
    }
}

@View
internal fun SignUpForm(accounts: Accounts, onDone: () -> Unit) {
    let email = state("")
    let password = state("")
    let error = state<String?>(null)
    let valid = derived { validation.isEmail(email.value) and password.value.charCount() >= 12 }
    Column(gap = 12.dp, modifier = Modifier.padding(24.dp)) {
        TextField(email, label = "Email")
        SecureField(password, label = "Password")
        let problem = error.value
        if problem != null {
            Text(problem, modifier = Modifier.role(Role.Alert) + Modifier.ink(theme().palette.error))
        }
        Button("Create account", enabled = valid.value) {
            match accounts.signUp(email.peek()) {
                Ok(_) -> onDone()
                Err(e) -> { error.value = e.message }
            }
        }
    }
}
```

## Layout on every device

`Row`, `Column`, `Stack`, `Grid` (named areas, fractions, `auto` tracks), `Flow` (wrapping), `Scroll` and `Split` lay components out, much as flexbox and CSS grid do. Lengths are in `dp`, independent of the screen's density.

`Adaptive` chooses a layout by the width class of the space a component is given: `Compact` (under 600 dp), `Medium` (600 to 840) or `Expanded` (840 and over). Because it reads its own space, not the screen, the same component works on a phone, in a side panel or in a split view:

```kotlin dovy
// file: mail/src/mail.dovy
import dovy.ui.*

internal value Message(id: Int, from: String, subject: String) {}

internal fun sampleMail(): List<Message> = [
    Message(1, "Ada", "The analytical engine"),
    Message(2, "Grace", "A bug in the relay"),
    Message(3, "Alan", "On computable numbers"),
]

const PLACES: List<NavItem> = [
    NavItem("Inbox", Icons.Mail, badge = "3"),
    NavItem("Starred", Icons.Star),
    NavItem("Settings", Icons.Settings),
]

@View
internal fun MessageList(messages: State<List<Message>>, open: State<Int>) {
    LazyColumn(messages.value, key = { it.id }, label = { it.subject }, modifier = Modifier.weight(1)) { m ->
        Row(gap = 12.dp, align = Align.Center, modifier = Modifier.padding(8.dp)) {
            Avatar(m.from, size = 32.dp)
            Column {
                Text(m.from, style = Type.Caption)
                Link(m.subject) { open.value = m.id }
            }
        }
    }
}

@View
internal fun Reader(messages: State<List<Message>>, open: State<Int>) {
    let m = messages.value.find { it.id == open.value }
    Card(modifier = Modifier.weight(1)) {
        Text(m?.subject ?? "No message open", style = Type.Title)
        Text(if m == null then "Choose one on the left." else "From ${m.from}")
    }
}

@View
internal fun Mail(messages: State<List<Message>>) {
    let place = state(0)
    let open = state(0)
    Adaptive { size ->
        match size.width {
            SizeClass.Compact  -> MessageList(messages, open)
            SizeClass.Medium   -> Row {
                NavigationRail(place, PLACES)
                MessageList(messages, open)
            }
            SizeClass.Expanded -> Row(gap = 16.dp) {
                NavigationRail(place, PLACES, expanded = true)
                MessageList(messages, open)
                Reader(messages, open)
            }
        }
    }
}
```

`LazyColumn`, `LazyRow` and `LazyGrid` build only the items on screen, keyed by an identity you give, so a list of a million rows scrolls as fast as one of ten; with `label`, tests and screen readers find an item that is not built yet. `NavigationRail` shows icons over their names, or beside them when `expanded`, as a sidebar.

## Loading data

Components run on the window's fiber. Work that loads or saves data runs in a `task`, and writes state when it is done; until then the component shows that it is waiting:

```kotlin dovy
// file: mail/src/loading.dovy
import dovy.ui.*

@View
internal fun LoadingMail(load: () -> List<Message>) {
    let messages = state<List<Message>>([])
    let loading = state(true)
    task {
        messages.value = load()
        loading.value = false
    }
    if loading.value {
        Spinner(label = "Loading mail")
    } else {
        Mail(messages)
    }
}
```

Other fibers hand results to the window with `window.post { ... }`, which runs the action on the window's fiber before the next frame. The compiler's shareability checks ([Concurrency](09-concurrency.md)) apply: a plain object cannot be reached from another fiber, so a race with the interface does not compile.

## Themes and animation

A `Theme` holds the palette, the type scale, the spacing unit and the corner radius; components read the theme, never raw colours, so `window.setTheme(Theme.dark)` restyles the whole window at once (`Theme.light`, `Theme.dark` and `Theme.highContrast` are built in, and an application makes its own with `copy`). `animate(target, motion)` moves a value towards its target with a tween or a spring on the window's clock, and jumps to the end when the system asks for reduced motion.

## Testing

```kotlin dovy
// file: mail/src/mail_test.dovy
import dovy.ui.*

test "the counter cannot go below zero" {
    let screen = render { Counter(start = 1) }
    screen.find(byLabel("−")).click()
    expect(screen.find(byText("0"))).toFindOne()
    expect(screen.find(byLabel("−"))).toBeDisabled()
}

test "an account needs a real address and a long password, once" {
    let accounts = Accounts(["ada@example.com"])
    var done = false
    let screen = render { SignUpForm(accounts) { done = true } }
    screen.find(byLabel("Email")).type("ada@example")
    screen.find(byLabel("Password")).type("correct horse battery")
    expect(screen.find(byLabel("Create account"))).toBeDisabled()
    screen.find(byLabel("Email")).type(".com")
    screen.find(byLabel("Create account")).click()
    expect(screen.find(byRole(Role.Alert))).toHaveText("ada@example.com already has an account")
    assert(not done)
    screen.find(byLabel("Email")).setText("grace@example.com")
    screen.find(byLabel("Create account")).click()
    assert(done)
}

test "the mail adapts to the space it is given" {
    for (width, rails, readers) in [(400, 0, 0), (700, 1, 0), (1000, 1, 1)] {
        let screen = render(width = f32(width), height = 420) { Mail(state(sampleMail())) }
        expect(screen.find(byType<NavigationRail>())).toFind(rails)
        expect(screen.find(byType<Reader>())).toFind(readers)
        expect(screen.find(byType<MessageList>())).toFindOne()
    }
}

test "a click on a subject opens it in the reader" {
    let screen = render(width = 1000, height = 420) { Mail(state(sampleMail())) }
    screen.find(byLabel("A bug in the relay")).click()
    expect(screen.find(byRole(Role.Heading).inside(byType<Reader>()))).toHaveText("A bug in the relay")
}

test "the mail shows a spinner, then what was loaded" {
    var calls = 0
    let screen = render(width = 700, height = 420) {
        LoadingMail {
            calls += 1
            sampleMail()
        }
    }
    expect(screen.find(byRole(Role.ProgressBar))).toFindNone()
    expect(screen.find(byRole(Role.Link))).toFind(3)
    assert(calls == 1)
}
```

```text
mail$ dovy test
test result: ok. 5 passed, 0 failed; 0.01 s
```

```text
mail$ dovy run
wrote phone.png, tablet.png, desktop.png and dark.png
```

- **`render { }`** builds components headlessly, runs them to idle before every action and expectation, and drives them as a user would: find by role, label, text or type, click, type, press keys. Golden images (`toMatchGolden`) are compared per pixel, identically on every platform, and `dovy test --update-goldens` writes them.
- **The accessibility audit**, `expect(screen).toPassAudit()`, checks labels, target sizes, contrast and a Tab order that follows the reading order.
- **Shell tests** run the same actions against a real window through the system's input (`products/ui/shell-linux`, `products/ui/shell-windows`).

## Building for each device

| Device | Shell | Drawing | Accessibility | Status |
|---|---|---|---|---|
| Linux | `products/ui/shell-linux` | Vulkan, or the processor, on X11 and Wayland | AT-SPI | Runs |
| Windows | `products/ui/shell-windows` | Direct3D 12, or the processor | UI Automation | Tested under Wine |
| macOS | `products/ui/shell-macos` | Metal, or the processor | NSAccessibility | Runs |
| The web | `--target wasm32-web`, with `--prerender` for a page that shows its first frame before the program loads | WebGPU, or WebGL 2, in a canvas | ARIA through a semantic DOM layer | Tested in Chrome and Firefox; tried in Safari on iOS (the Simulator, drawing on the processor) |
| iOS, Android | | Metal, Vulkan | the platform's | Run in the iOS Simulator and the Android emulator, not yet on a phone |

## Performance targets

Gated like the compiler's other performance targets: 120 frames a second while scrolling a long list on a mid-range phone; first frame within 100 ms of start on desktop; a desktop application of moderate size under 15 MB; on the web, the runtime and toolkit under 1.5 MB compressed.

## Why draw everything

Translating to each platform's own widgets would let their differences leak into every application, and rendering through the browser's DOM would make the web the one platform that looks and measures text differently. Drawing everything with one renderer gives the same layout, text and pixels everywhere, tested once; the costs (a semantic layer for accessibility, prerendering for search engines, a download budget) are paid by the toolkit rather than left to each application. The comparison is in [chapter 30.7 of the specification](../spec/30-user-interfaces.md#307-the-web).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
