# API reference

The `ui` package as it is specified in [chapter 30 of the specification](../../spec/30-user-interfaces.md) and used in the [user interfaces guide](../../docs/19-user-interfaces.md). Names may still change while it is built, and the full set of components is settled as the toolkit is.

> **Being built.** The core of Dovy-UI runs headless today: components, state, layout, focus, finding and acting on elements, and component tests ([Status](status.md)). Windows, drawing and the GPU come next. Examples on this page that use parts not built yet are marked in [Status](status.md).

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
| `commands { }`, `Command(name, keys, enabled) { }`, `Key`, `Mod` | Keyboard shortcuts and menu commands |
| `ref<T>()`, `.current` | A typed handle to a component on screen |
| `ui.find(byId, byRole, byLabel, byText, byType<T>())`, `and`, `inside`, `near`, `handle.find(...)`, `Modifier.id(name)` | Any element on screen, from any package |
| `focus()`, `scrollIntoView()`, `show()`, `hide()`, `enable()`, `disable()`, `click()`, `bounds`, `style { }`; typed actions per element (`text`, `insert`, `value`, `scrollTo`, `open`, `play`); `item(index)`, `item(key)`, `cell(row, column)`; `override { }`, `clearOverrides()` | Acting on any element directly |
| `Modifier.onLayout { bounds -> }`, `measure`, `place` | Sizes after layout and custom layouts |

## Components

| Group | Components |
|---|---|
| Text and input | `Text`, `TextField`, `SecureField`, `Button` |
| Layout | `Row`, `Column`, `Stack`, `Grid`, `Flow`, `Scroll`, `Split`, `Adaptive` |
| Lists | `LazyColumn`, `LazyRow`, `LazyGrid` |
| Navigation | `NavRail`, `NavDrawer`, bottom bars, sheets, dialogs and menus that adapt to the space |
| Feedback | `Spinner` |

## Layout and units

`dp`, `sp`, `Align`, `SizeClass.Compact`, `Medium`, `Expanded`, `Modifier` (padding, background, scale and the rest).

## Styling

`Theme` (`colors`, `type`, `shapes`, spacing, motion), `Tokens`, `Type`, `Color`, `Shapes`, `ui.theme.cupertino`, `ui.theme.material`, `animate(value, spec)`, `Spring`.

## Testing

`ui.test`: component tests with `render { }` and `@Variants`; application tests with `launch()`, `app.device`, `app.keyboard`, `app.pointer`, `app.touch`, `measureFrames`, `screenshot`; finders (`byText`, `byId`, `byType<T>()`, `byIcon`, `byTooltip`, `byLabel`, `byRole`, `byPredicate`, `inside`, `containing`, `near`, `app("label")`); actions (`click`, `longPress`, `type`, `drag`, `fling`, `scrollIntoView`); expectations (`toFindOne`, `toFindNone`, `toFind(n)`, `toHaveText`, `toBeDisabled`, `toHaveSemantics`, `toMatchGolden`, `toMeet(Guideline...)`, `toBeAccessible`); focus (`tabOrder()`, `pressTab()`, `pressArrow(dir)`, `focused()`); `advance(d)`, `frame()`.


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
