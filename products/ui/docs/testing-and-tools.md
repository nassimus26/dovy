# Testing and tools

A fast loop while building an interface, and two kinds of tests: component tests that need no running application, and application tests that launch the real application and use it as a person would.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../../spec/30-user-interfaces.md)) and ## Two kinds of tests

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
import dovy.ui.*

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
import dovy.ui.*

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

What Dovy-UI takes from Flutter's test APIs (`WidgetTester`, finders, matchers, `integration_test`, golden files, the accessibility guidelines and Patrol) is listed in [30.12 of the specification](../../../spec/30-user-interfaces.md#3012-testing-component-tests-and-application-tests).

, contrast, target sizes) and layouts at every size class and at 200% text size run with `dovy test`.

## Live reload

`dovy run --watch` puts each change into the running program when a file is saved. Changed and new functions, components, states, types and closures are loaded into it between two frames, and every component runs again with its state as it is: a counter keeps its count while the code around it changes. A state is found again by its component and by the name of the variable it is given to, `let count = state(0)`, so adding, moving or removing other states does not disturb it. One whose type changed starts again, and the window says which, on standard error and in `window.resetOnReload`.

The program starts again when a change cannot be put into it: a type it already uses got other fields, or `main` itself changed, which has run already. The watch says why, and the window takes back each state that holds a number, a `Bool` or a `String`. `window.saveState()` and `window.restoreState(text)` do the same by hand, in tests for instance. A build with errors shows them and leaves the running program as it is.

**On Android.** `dovy run --watch --target android-x64` installs the application on the running emulator and starts it there, and puts each change into it in the same way; a phone connected with USB debugging takes `--target android-arm64`. What the application prints is shown, and Ctrl-C ends it. It needs the Android SDK, its NDK and a JDK. The application is named `cc.dovy.<name of the package>`, or what `DOVY_ANDROID_APP` says, and `ANDROID_SERIAL` chooses among several devices. Without `--watch`, the application is installed and started once.

Linux, macOS and Windows load changes this way, except a program Microsoft's linker links on Windows, which starts again after each change.

## Previews

A function marked `@Preview` shows a component at a size, in a theme, under touch, at a text size or right to left: `@Preview(name = "board-phone-dark", width = 390, height = 760, dark = true, touch = true)`. `dovy test --previews DIR` draws every preview of the project as a PNG file in `DIR`, with the reference rasterizer, and runs no other test. In VS Code, the command **Dovy: Show UI Previews** shows them side by side beside the editor and draws them again each time a Dovy file of the project is saved. In IntelliJ IDEA and Android Studio, **Tools > Show UI Previews** shows them in the Dovy Previews tool window, drawn again on save too.

## Inspector

Ctrl+Shift+I in a running window picks an element on the screen: the pointer highlights what is under it, a click picks it. The IDEs show the whole tree beside the code: VS Code's Dovy UI Inspector view (in the Explorer) and IntelliJ's Dovy UI Inspector tool window list the elements of a program run from the IDE, with each element's type, the component it comes from, its words, its box in dp and its state, kept up to date while it runs, and choosing one highlights it in the window. They meet through a file: the IDE names it in `DOVY_UI_INSPECT` for the programs it runs (and, in VS Code, its terminals), each window writes its tree there when it changes, at most four times a second, and reads the element to highlight from the same name with `.select` added.

Planned: each component's state, redraw counts and the frame timeline in the same views, through `dovy dap`.


---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
