# Layout

Responsiveness is part of layout, not a separate mechanism: every component lays itself out from the space its parent gives it, so the same component works on a phone, in a side panel of a desktop window, or in a split view.

> **Being built.** The core of Dovy-UI runs headless today: components, state, layout, focus, finding and acting on elements, and component tests ([Status](status.md)). Windows, drawing and the GPU come next. Examples on this page that use parts not built yet are marked in [Status](status.md).

## Constraints

A parent gives each child a minimum and maximum size; the child picks its size within them. Layout is one pass, constraints down and sizes up, cached and recomputed only below a change.

| Container | Lays out |
|---|---|
| `Row`, `Column` | In a line, with `gap`, alignment and weights |
| `Stack` | On top of each other |
| `Grid` | In tracks, with named areas, fractions and `auto` tracks |
| `Flow` | In a line that wraps |
| `Scroll` | Larger than its space, scrolled |
| `Split` | Two panes with a divider the user moves |

Together they cover what flexbox and CSS grid do.

## Units

Lengths are in density-independent `dp`, text in `sp`, which follows the user's text size. Layouts are tested at 200% text size by `dovy test`.

## Size classes

The width a component is given falls in a class: `Compact` (under 600 dp), `Medium` (600 to 840) or `Expanded` (840 and over), and likewise for height. `Adaptive { size -> ... }` chooses a layout by class:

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

`Adaptive` reads the space its own parent gives, not the screen: container queries, not screen queries.

## Device facts as state

Orientation, safe areas (notches, rounded corners, the keyboard), the pointer kind (touch, mouse, pen), hover and the window's size are state, so a change re-lays out only what reads it. Touch targets grow to 48 dp under touch.

## Adaptive components

The standard components adapt by themselves: navigation shows as a bottom bar, a rail or a drawer; dialogs become full-screen sheets on compact widths; menus become bottom sheets under touch; tables become lists of cards. Right-to-left layouts mirror automatically from the locale.


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
