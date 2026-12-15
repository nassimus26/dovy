# API reference

The `ui` package as it is specified in [chapter 30 of the specification](../../spec/30-user-interfaces.md) and used in the [user interfaces guide](../../docs/19-user-interfaces.md). Names may still change while it is built, and the full set of components is settled as the toolkit is.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../spec/30-user-interfaces.md)) and not built yet. This reference lists the API as designed.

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

`ui.test`: `render { }`, `byRole`, `byLabel`, `click`, `type`, `scroll`, `matchesGolden`, `Role`.


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
