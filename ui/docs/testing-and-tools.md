# Testing and tools

A fast loop while building an interface, and two kinds of tests: component tests that need no running application, and application tests that launch the real application and use it as a person would.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../spec/30-user-interfaces.md)) and ## Two kinds of tests

| | Component tests | Application tests |
|---|---|---|
| Runs the application | No: components rendered in the test's process | Yes: the real build, in its own process, on each platform |
| Speed | Milliseconds | Seconds; the application is built once per run |
| Input | Events given to the components | The platform's real input path: window system, simulator, device, browser |
| Reaches | Your components | The whole device: system dialogs, permissions, notifications, back gesture, background, rotation |
| Command | `dovy test` | `dovy test --app`, with `--platform`, `--browser`, `--device` |

Both use the same finders, actions and expectations, the same as the application uses at run time ([direct manipulation](coming-from-flutter.md#acting-on-any-element)). Both wait by themselves: there are no sleeps and nothing like Flutter's `pumpAndSettle`.

## Component tests

```kotlin dovy preview
import ui.test.*

@Variants(theme = [Theme.Light, Theme.Dark], textScale = [1.0, 2.0])
test "the counter cannot go below zero" {
    let screen = render { Counter(start = 1) }
    screen("−").click()
    expect(screen.find(byRole(Role.Text))).toHaveText("0")
    expect(screen("−")).toBeDisabled()
    expect(screen).toMatchGolden("counter-zero.png")      // same pixels on every machine
    expect(screen).toMeet(Guideline.tapTargets, Guideline.labels, Guideline.contrast)
}
```

Component tests render headlessly on the CPU rasterizer with bundled fonts and a fake clock. `@Variants` runs one test per platform, size class, theme, text size or locale, like Flutter's `TargetPlatformVariant`. For an exact animation test, `screen.advance(300.ms)` steps the clock frame by frame.

## Application tests

```kotlin dovy preview
import ui.test.*

test "a new user signs up and sees the welcome screen" {
    let app = launch(fakes = [test.http])
    test.http.on(Post, "https://api.example.com/users").returns(201, json)

    app("Sign up").click()
    app("Email").type("ada@example.com")
    app("Password").type("correct horse battery")
    app.keyboard.press(Key.Enter)

    app.device.allowPermission(Permission.Notifications)   // the system's own dialog
    expect(app.find(byRole(Role.Heading))).toHaveText("Welcome, Ada")
    expect(app).toBeAccessible()
}
```

```sh
dovy test --app --platform all            # macOS, Windows, Linux, web, iOS simulator, Android emulator
dovy test --app --device "Pixel 9"        # a connected phone
dovy test --app --browser all --shard 1/4 # Chromium, Firefox and WebKit, a quarter of the tests
dovy test --app --watch                   # keep the application running, rerun after each change
dovy test --record                        # use the application and get the test written for you
```

A failing application test leaves a video, a screenshot and element tree at each step, the application's logs and a trace that `dovy dap` replays. A test that passes only on a retry is reported as flaky.

What Dovy-UI takes from Flutter's test APIs (`WidgetTester`, finders, matchers, `integration_test`, golden files, the accessibility guidelines and Patrol) is listed in [30.12 of the specification](../../spec/30-user-interfaces.md#3012-testing-component-tests-and-application-tests).

, contrast, target sizes) and layouts at every size class and at 200% text size run with `dovy test`.

## Live reload

A development build reloads changed component functions into the running application and keeps its state, through the compiler's per-function machine-code reuse.

## Previews

A function marked `@Preview` renders in the IDE plugins at chosen size classes, themes, text sizes and locales, side by side.

## Inspector

`dovy dap` shows the component tree, each component's state, layout bounds and redraw counts, and the frame timeline.


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
