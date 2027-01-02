# Components and state

A component is a function marked `@View`. It describes what to show; Dovy-UI calls it again when the state it read changes, and redraws only what changed.

> **Being built.** The core of Dovy-UI runs headless today: components, state, layout, focus, finding and acting on elements, and component tests ([Status](status.md)). Windows, drawing and the GPU come next. Examples on this page that use parts not built yet are marked in [Status](status.md).

## State and effects

| Tool | Does |
|---|---|
| `state(v)` | A value kept at this place in the tree across calls, read and written through `.value` |
| `derived { ... }` | A value computed from other state, recomputed only when they change |
| A `shared class` model or a `Signal` | Application state outside the tree, observed by any number of components and changed by other fibers |
| `onAppear { }`, `onChange(of = x) { }` | Work when a component appears, or when a value changes |
| `task { }` | A fiber tied to the component: cancelled when it leaves the tree |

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

## Forms

A form is a value of your own type. What each field asks is written once, on the type:

```kotlin dovy preview
type Port = Int where 1 <= it and it <= 65535

value Server(@NotBlank host: String, port: Port)

@View
fun ServerForm(save: (Server) -> Unit) {
    let host = state("")
    let port = state("")
    let f = form { Server(host.value, port.value.toInt() ?? 0) }
    Column(gap = 8.dp) {
        FormField(f, "host") { TextField(host, label = "Host") }
        FormField(f, "port") { TextField(port, label = "Port") }
        Button("Save") { f.submit { server -> save(server) } }
    }
}
```

- **What was typed stays.** With `70000` in the port, the field keeps `70000` and shows *must be between 1 and 65535* under it.
- **An error shows once its field was changed**, or once a submission was tried.
- **`f.value` is a `Server?`**: null until nothing is broken. `f.errors` lists everything broken now.
- **`submit` gives the value only when it is right.** Otherwise it shows every error and moves the focus to the first field in error.
- **A value inside the value** has its path: `FormField(f, "server.port")`. Write its constructor in the form, `form { Backup(name.value, Server(...)) }`: when a function of yours makes it, the fields after it show their errors only once it can be made, and an error of a value further inside it is under no field, since its path starts with the name of its type.

## Data from other fibers

Components run on one fiber pinned to the platform's UI thread. Loading and saving happen on other fibers, which change what the interface shows through a `shared class` model or a channel. The compiler's shareability checks apply: a plain object cannot be reached from another fiber, so a race with the interface does not compile.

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

## Lists

`LazyColumn`, `LazyRow` and `LazyGrid` build only the items on screen, keyed by an identity the program gives, so a list of a million rows scrolls as fast as one of ten. Items keep their state as they scroll out and back, by key.

## Why no virtual tree

Frameworks that diff a virtual tree rebuild a description of the whole subtree on every change and compare it with the last one. Dovy-UI records which state each component read while it ran, and on a change calls again only the components that read it. The work per change is proportional to what changed, not to the size of the screen.


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
