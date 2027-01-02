# Focus and the keyboard

Keyboard focus in Dovy-UI follows rules you can apply by reading the code: the Tab order is the order of the source, arrow keys move by the structure of the layout, and focus belongs to a component's identity, so nothing has to be created, kept or disposed to make a component focusable. This page follows [30.9 of the specification](../../../spec/30-user-interfaces.md#309-focus-and-the-keyboard).

> **Being built.** The core of Dovy-UI runs headless today: components, state, layout, focus, finding and acting on elements, and component tests ([Status](status.md)). Windows, drawing and the GPU come next. Examples on this page that use parts not built yet are marked in [Status](status.md).

## The rules

| Rule | What it means |
|---|---|
| Source order is Tab order | Focusable components are visited in the order they appear in the tree. Layout, right-to-left, scrolling and animation never change it |
| Groups are one stop | `FocusGroup { }` is entered by Tab, walked through, then left. `Modifier.focusOrder(n)` reorders members inside one group only |
| Arrow keys follow structure | Left and right in a row, up and down in a column, by row and column in a grid; geometry only where you ask for it with `Directional.Spatial` |
| Focus belongs to identity | Focus survives a redraw, a reorder of a list and a move of a keyed component. There is no `FocusNode` |
| Focus always lands somewhere | When the focused component goes away, focus moves to its neighbour in the group, then to the group itself |
| Dialogs trap and give back | Tab cycles inside a dialog, sheet, menu or popover; closing it returns focus to what opened it |
| Autofocus after layout | `Modifier.autofocus()` acts in the first frame, after layout; two in one window is a warning |
| One order for everyone | The screen reader reads in the same order as Tab |
| Shortcuts are commands | `commands { Command(...) }`, resolved from the focused component up to the window, with `Mod` meaning `Cmd` or `Ctrl` |

## Focus from code

Focus can be moved from any code of the window, to any element, through a handle or a query ([Direct manipulation](coming-from-flutter.md#acting-on-any-element)). An element that is off screen in a lazy list is built and scrolled into view first, and elements from other packages are reached the same way, by their label or role:

```kotlin dovy preview
Button("Edit title") { ui.find(byLabel("Title")).first()?.focus() }
Button("Last order") { orders.current?.item(key = last.id)?.focus() }
Button("Fix the error") { ui.find(byRole(Role.Input) and { it.invalid }).first()?.focus() }
```

In Flutter each of these needs a `FocusNode` created, kept and disposed for the target in advance, and nothing at all can be done for a widget from a package that does not expose one.

## Ordering a form

```kotlin dovy preview
@View
fun Login(model: LoginForm) = Column(gap = 12.dp) {
    TextField(model.user, label = "User", modifier = Modifier.autofocus())
    SecureField(model.password, label = "Password")
    FocusGroup {
        Row(gap = 8.dp) {
            Button("Cancel", modifier = Modifier.focusOrder(2)) { model.cancel() }
            Button("Sign in", modifier = Modifier.focusOrder(1)) { model.submit() }
        }
    }
    commands {
        Command("Sign in", keys = [Key.Enter], enabled = model.valid) { model.submit() }
    }
}
```

## Testing the order

```kotlin dovy preview
test "login tab order" {
    let ui = render { Login(LoginForm()) }
    assert(ui.tabOrder().labels() == ["User", "Password", "Sign in", "Cancel"])
    ui.pressTab()
    assert(ui.focused()?.label == "Password")
}
```

The inspector draws the Tab order as numbers over the window, and reports two commands bound to the same keys.


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
