# Coming from Flutter

Dovy-UI was designed against what makes Flutter hard: a framework with many layers to learn before anything works, focus that moves on its own, no way to reach a widget and change it, and a long list of objects to create and dispose by hand. This page maps what a Flutter developer knows to Dovy-UI, and lists what is simply gone. The full list of rules, with the check that keeps each one, is [30.11 of the specification](../../spec/30-user-interfaces.md#3011-what-dovy-ui-rules-out).

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../spec/30-user-interfaces.md)) and not built yet. The examples on this page show the toolkit as it is designed; they do not compile yet.

## What you no longer need

| In Flutter | In Dovy-UI |
|---|---|
| `StatelessWidget`, `StatefulWidget` and its `State` class | A function marked `@View` |
| `setState` | Assign to a `state(...)`; only what reads it is redrawn |
| `BuildContext`, `Theme.of(context)`, `Provider.of(context)` | `ambient<T>()`, checked by the compiler |
| `dispose()` for controllers, focus nodes, subscriptions | Nothing: what a component creates is released when it leaves the tree |
| `FocusNode`, `FocusScope`, traversal policies | Source order, `FocusGroup`, `focusOrder`, and `focus()` on any handle ([Focus and the keyboard](focus-and-keyboard.md)) |
| `GlobalKey` to reach a widget | `ref<T>()` or `ui.find(byId(...))` |
| `Padding`, `Center`, `SizedBox`, `Container` wrappers | Modifiers and parameters on the component itself |
| Provider, Riverpod, Bloc, GetX | `state`, `derived`, `shared class` models, signals |
| `FutureBuilder`, `StreamBuilder` | `load(key) { }` and signals read as state |
| Navigator 1.0, Router 2.0, go_router | One typed router; routes are an `enum` or data classes |
| `Form`, `GlobalKey<FormState>` | A form bound to a data class with `@Range`, `@Length`, `@Pattern` |
| Slivers and `NestedScrollView` | `Scroll` with nested scrolls handing over by default and collapsing headers as a parameter |
| `AnimationController`, `Tween`, `Ticker` mixins | `animate(value, spec)` and `Timeline` |
| Method channels and Pigeon | Typed direct calls to C, Swift, Objective-C, Java and Kotlin |
| `build_runner`, `json_serializable`, `freezed` | Compile-time annotations of the language |
| Isolates and `compute()` copying data | `task { }` fibers sharing memory, checked for races |

## Reaching a component and changing it

Flutter makes you plan, before building a widget, every way the program will ever act on it. Dovy-UI keeps the declarative style and adds direct access:

```kotlin dovy preview
import ui.*

@View
fun Editor(doc: Document) {
    let title = ref<TextField>()
    Column(gap = 8.dp) {
        TextField(doc.title, label = "Title", ref = title)
        Button("Rename") {
            title.current?.focus()
            title.current?.selectAll()
        }
        Button("Lock") {
            for field in ui.find(byType<TextField>()) {
                field.override { enabled = false }       // set on screen, without changing the code above
            }
        }
    }
}
```

This reaches into components from other packages too: `ui.find` searches the whole window, a package cannot hide its components from it, and grids and lists are found by their accessibility role, so `ui.find(byRole(Role.Grid)).first()?.cell(row = 2, column = 1)?.focus()` works on a data grid you did not write. In Flutter that means changing the package's code.

A handle is `null` once its component is gone, so a stale handle never crashes. `Modifier.onLayout { bounds -> }` and `handle.bounds` give sizes after layout; state changed there lays out again before the frame is drawn, so you can measure, then adjust, without flicker.

## Layout errors become compile errors

Flutter reports "RenderFlex overflowed", "Vertical viewport was given unbounded height" and "Incorrect use of ParentDataWidget" at run time. In Dovy-UI a child's layout modifiers are typed by its parent, so `weight` outside a `Row` or `Column` does not compile, and an unbounded child in a scroll is a compile error where the types show it. What only shows at run time is a diagnostic naming your component and the fix, while the frame still draws.

## Things that stay the same everywhere

- Golden images are identical on every machine: one CPU rasterizer and bundled fonts.
- An upgrade of Dovy-UI never changes your application's look: the design system is versioned and moved by choice.
- No shader is compiled while the application runs, so there is no first-run jank.
- The web build is accessible, searchable with the browser's find, and selectable, by default.


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
