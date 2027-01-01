# Styling and animation

Styles are values: a theme is a set of typed tokens, components read tokens and never raw values, and a change of theme restyles an application at once.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../../spec/30-user-interfaces.md)) and not built yet. The examples on this page show the toolkit as it is designed; they do not compile yet.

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

## Playing over time

`animate` settles at a target. For what plays instead (a 3D animation, a simulation, a clock on screen), `frameClock(running)` gives the time that has run while `running` since the component first asked, on the window's clock. While it runs, the component runs again on every frame and the shells keep drawing; paused, it holds its time and asks for no frames. Put it in a small component, so that only that component runs each frame, and tests move it with `screen.advance(...)` as they move `animate`.

```dovy
@View
fun Player(scene: Scene, playing: Bool, camera: State<OrbitCamera>) {
    let t = frameClock(playing)
    SceneViewport3D(scene.at(0, f64(t.nanos) / 1e9, looping = true), camera, modifier = Modifier.fill())
}
```


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
