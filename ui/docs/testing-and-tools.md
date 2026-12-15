# Testing and tools

A fast loop while building an interface, and tests that check the same pixels on every platform.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../spec/30-user-interfaces.md)) and not built yet. The examples on this page show the toolkit as it is designed; they do not compile yet.

## Tests

```kotlin dovy preview
import ui.test.*

test "the counter cannot go below zero" {
    let screen = render { Counter(start = 1) }
    screen.byLabel("−").click()
    assert screen.byRole(Role.Text).text == "0"
    assert not screen.byLabel("−").enabled
    screen.matchesGolden("counter-zero.png")       // same pixels on every platform
}
```

`ui.test` drives components headlessly on the CPU rasterizer: find by semantics (`byRole`, `byLabel`), click, type, scroll and wait on the virtual clock. Golden images are compared per pixel with a tolerance, rendered identically on every platform. Accessibility checks (labels, contrast, target sizes) and layouts at every size class and at 200% text size run with `dovy test`.

## Live reload

A development build reloads changed component functions into the running application and keeps its state, through the compiler's per-function machine-code reuse.

## Previews

A function marked `@Preview` renders in the IDE plugins at chosen size classes, themes, text sizes and locales, side by side.

## Inspector

`dovy dap` shows the component tree, each component's state, layout bounds and redraw counts, and the frame timeline.


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
