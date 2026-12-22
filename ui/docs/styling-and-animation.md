# Styling and animation

Styles are values: a theme is a set of typed tokens, components read tokens and never raw values, and a change of theme restyles an application at once.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../spec/30-user-interfaces.md)) and not built yet. The examples on this page show the toolkit as it is designed; they do not compile yet.

## Themes

A `Theme` holds colors, a type scale, shapes, spacing and motion as typed tokens. Light, dark and high-contrast variants follow the system setting unless the application chooses one.

Dovy-UI has one design system by default, its own, the same on every platform. An application may supply its own theme, or a platform-flavored one, `ui.theme.cupertino` or `ui.theme.material`, without changing its components.

## Animation

`animate(value, spec)` interpolates a change of state with springs or curves, at the display's refresh rate, and respects the system's reduced-motion setting.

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


---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
