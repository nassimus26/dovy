# API reference

The `ui` package as it is specified in [chapter 30 of the specification](../../../spec/30-user-interfaces.md) and used in the [user interfaces guide](../../../docs/19-user-interfaces.md). Names may still change while it is built, and the full set of components is settled as the toolkit is.

> **Being built.** Dovy-UI runs today headless and in a Linux window (X11): components, state, layout, focus, text editing, the standard components below, finding and acting on elements, the CPU renderer with real fonts, and component and application tests ([Status](status.md)). The GPU renderers, the other platforms' shells and the web come next. Examples on this page that use parts not built yet are marked in [Status](status.md).

## Running

| Declaration | What it does |
|---|---|
| `ui.run(window)` | Runs an application with one window |
| `Window(title, theme) { ... }` | A window and its content |
| `@View` | Marks a function as a component |
| `@Preview` | A component rendered in the IDE |

## State and effects

| Declaration | What it does |
|---|---|
| `state(v)` | State kept at this place in the tree; `.value` |
| `derived { ... }` | Computed state |
| `onAppear { }`, `onChange(of) { }` | Effects |
| `task { }` | A fiber tied to the component |
| `navigate(route)` | Moves to another screen |

## Focus and direct access

| Declaration | What it does |
|---|---|
| `FocusGroup { }`, `Modifier.focusOrder(n)`, `Modifier.autofocus()`, `Modifier.focusable()` | Focus order and groups |
| `focused()` | Whether this component has focus, as state |
| `commands { }`, `Command(name, keys, enabled, menu) { }`, `Key`, `Mod` | Keyboard shortcuts and menu commands; `menu` names the menu of the macOS menu bar that shows it (`"Actions"` by default) |
| `ref<T>()`, `.current` | A typed handle to a component on screen |
| `F(..., modifier = ..., key = ..., ref = ...)` | Taken by every `@View` without declaring them, for its root |
| `expose { fun open(); let month: Int = ... }`, `handle.view<F>()`, `query.view<F>()` | A component's own typed actions and values, read from any package |
| `ui.find(byId, byRole, byLabel, byText, byType<T>())`, `and`, `inside`, `near`, `handle.find(...)`, `Modifier.id(name)` | Any element on screen, from any package |
| `focus()`, `scrollIntoView()`, `show()`, `hide()`, `enable()`, `disable()`, `click()`, `bounds`, `style { }`; typed actions per element (`text`, `selection`, `selectText(start, end)`, `insert`, `value`, `scrollTo`, `open`, `play`); `item(index)`, `item(key)`, `cell(row, column)`; `override { }`, `clearOverrides()` | Acting on any element directly |
| `Modifier.onLayout { bounds -> }`, `measure`, `place` | Sizes after layout and custom layouts |

## Components

| Group | Components |
|---|---|
| Text and input | `Text`, `TextField` (with `onSubmit`), `SecureField`, `TextArea`, `Button`, `Checkbox`, `Switch`, `Slider`, `RadioGroup`, `Select`, `DatePicker` (a month in a popup, a range, any locale and first day of the week), `Chip`, `InputChip`, `IconButton`, `Link` |
| Layout | `Row`, `Column`, `Stack`, `Box`, `Grid`, `Flow`, `Scroll`, `Split`, `Adaptive`, `Spacer`, `Card`, `Divider` |
| Lists and tables | `LazyColumn`, `LazyRow`, `LazyGrid`, `DataTable` with `TableColumn` (sortable columns, a chosen row) |
| Menus and surfaces | `MenuButton`, `MenuItem` (with its keys shown), `MenuDivider`, `ContextMenu(menu = { ... }) { content }` (secondary click, the Menu key or Shift+F10), `Dialog`, `Modifier.tooltip(text)`, `toast(message)` |
| The system's services | `Modifier.onDrop { dropped -> }` (files or text dragged from other applications, `Dropped(files, text)`), `Modifier.onDrag { Dropped(...) }` (what the element carries when it is dragged, null for nothing; inside the window on every system, to other applications on Linux, Windows and macOS), `chooseFile`, `chooseFiles`, `chooseFolder`, `chooseSaveFile` with `FileFilter(name, patterns)` (the system's file dialogs; `window.fileDialogs`, `ScriptedFileDialogs` in tests), `window.clipboard` |
| Navigation | `Tabs`, `NavigationRail` with `NavItem`s (a rail, or a sidebar when `expanded`, with badges), the router (`router`, `Routes`, `go`, `back`); bottom bars and sheets that adapt to the space are specified |
| Images and status | `Icon` with the built-in `Icons` (30 of them), `Picture` (an `Image`, from PNG or drawn), `Avatar`, `Badge`, `Spinner`, `ProgressBar` |
| Drawing and raw input | `Canvas(label, draw = { area -> ops })` (display-list operations for its bounds, `CanvasArea(bounds, scale, gpu)`, `gpu` true on a window a GPU renderer draws), `Modifier.onPointer { p -> }` (press, move and release in the element's own coordinates, captured until the release, `PointerInput(x, y, phase)`), `Modifier.onWheel { w -> }`, `Modifier.onKey { key, mods -> taken }` (keys of the focused element before shortcuts), `Modifier.onPinch`, `Modifier.onPan`, `Modifier.onLongPress`; Dovy-3D's [`Viewport3D`](../../3d/docs/viewport.md) is built on them |
| Text and fonts | `Weight`, `textWidth(text, size)`, `addFont(name, bytes)` for scripts the bundled Inter lacks |

## Layout and units

`dp`, `sp`, `Align`, `SizeClass.Compact`, `Medium`, `Expanded`, `Modifier` (`padding`, `paddingXY`, `paddingEdges`, `width`, `height`, `size`, `fillWidth`, `weight`, `background`, `corner`, `border`, `elevation`, `ink`, `tooltip`, `id`, `part`, `label`, `role` and the rest).

## Styling

`Theme` (`colors`, `type`, `shapes`, spacing, motion), `Tokens`, `Type`, `Color`, `Shapes`, `ui.theme.cupertino`, `ui.theme.material`, `animate(value, spec)`, `Spring`, `frameClock(running = true): Duration`.

## Testing

`ui.test`: component tests with `render { }` and `@Variants`; application tests with `launch()`, `app.device`, `app.keyboard`, `app.pointer`, `app.touch`, `measureFrames`, `screenshot`; finders (`byText`, `byId`, `byType<T>()`, `byIcon`, `byTooltip`, `byLabel`, `byRole`, `byPredicate`, `inside`, `containing`, `near`, `app("label")`); actions (`click`, `longPress`, `type`, `drag`, `fling`, `scrollIntoView`); expectations (`toFindOne`, `toFindNone`, `toFind(n)`, `toHaveText`, `toBeDisabled`, `toBeChecked`, `toBeUnchecked`, `toHaveSemantics`, `toMatchGolden`, `toMeet(Guideline...)`, `toBeAccessible`); focus (`tabOrder()`, `pressTab()`, `pressArrow(dir)`, `focused()`); `advance(d)`, `frame()`.


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
