# Focus and the keyboard

Keyboard focus in Dovy-UI follows rules you can apply by reading the code: the Tab order is the order of the source, arrow keys move by the structure of the layout, and focus belongs to a component's identity, so nothing has to be created, kept or disposed to make a component focusable. This page follows [30.9 of the specification](../../spec/30-user-interfaces.md#309-focus-and-the-keyboard).

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../spec/30-user-interfaces.md)) and not built yet. The examples on this page show the toolkit as it is designed; they do not compile yet.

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

Any component can be focused through a handle or a query. A grid gives its cells by row and column, and a cell that is off screen in a lazy grid is built and scrolled into view first:

```kotlin dovy preview
import ui.*

@View
fun Sheet(model: Table) {
    let grid = ref<LazyGrid>()
    Column {
        Button("Go to row 3, column 2") { grid.current?.cell(row = 2, column = 1)?.focus() }
        LazyGrid(model.rows, columns = model.columns.count, ref = grid) { row, column ->
            Cell(model.at(row, column))
        }
    }
}
```

Indices count from 0, so row 2 is the third row. In Flutter the same button needs a `FocusNode` for each cell, created and disposed in a `State`, handed to each cell as it is built, and a scroll computed by hand so that the cell exists before `requestFocus` is called.

## A grid from another package

Most grids in an application come from a package, not from your own code. Dovy-UI finds them by what they are, not by how they are written: every component that shows rows and columns declares them for accessibility, so any grid on screen answers to `cell(row, column)`, without its author's help and without changing its code:

```kotlin dovy preview
Button("Go to row 3, column 2") {
    ui.find(byRole(Role.Grid)).first()?.cell(row = 2, column = 1)?.focus()
}
```

A grid that does not declare its rows and columns fails the accessibility check of `ui.test`, so the packages that pass it all work this way.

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

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
