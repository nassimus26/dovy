# Dovy-UI documentation

The documentation of Dovy-UI, the user-interface toolkit of the Dovy ecosystem, step 5.5 of the [roadmap](../../spec/roadmap.md). The same pages are on the website at [dovy.cc/dovy-ui](https://dovy.cc/dovy-ui/index.html).

Dovy-UI is specified and being built: its core has components, state, layout, focus, finding and acting on any element, component tests with golden images, text from real fonts, full text editing and the standard components (buttons, fields, selects, menus, tooltips, toasts, cards, icons, tables), and a Linux window shows it ([Status](status.md)). The [Tasks example](../examples/tasks/README.md) puts them together in a small application. These pages describe the toolkit as it is designed, from [chapter 30 of the specification](../../spec/30-user-interfaces.md), and each says how much of it is built. It is built in two stages: the desktop and the web first, then iOS and Android.

| Part | Covers | Status |
|---|---|---|
| [Overview](overview.md) | What Dovy-UI is and the principles behind it | Written |
| [Getting started](getting-started.md) | A first window, built for the desktop and the web | Written (planned feature) |
| [Components and state](components-and-state.md) | `@View`, `state`, `derived`, effects, lists, models shared with fibers | Written (planned feature) |
| [Focus and the keyboard](focus-and-keyboard.md) | Tab order from the source, groups, arrow keys by structure, commands, focus from code | Written (planned feature) |
| [Layout](layout.md) | Constraints, rows, columns, grids, size classes, adaptive components | Written (planned feature) |
| [Styling and animation](styling-and-animation.md) | Themes, tokens, platform-flavored themes, animation | Written (planned feature) |
| [Rendering](rendering.md) | Layout, display lists, the GPU renderer, text, composition | Written (planned feature) |
| [Platforms](platforms.md) | macOS, Windows, Linux, iOS, Android; embedding | Written (planned feature) |
| [The web](the-web.md) | WebAssembly, the semantic DOM layer, prerendering | Written (planned feature) |
| [Coming from Flutter](coming-from-flutter.md) | What a Flutter developer no longer needs, acting on any element in one line, layout errors at compile time | Written (planned feature) |
| [Testing and tools](testing-and-tools.md) | Component tests, application tests that use the real application like a person, golden images, live reload, previews, the inspector | Written (planned feature) |
| [API reference](api-reference.md) | The `ui` package as specified | Written (planned feature) |
| [Status](status.md) | What it needs and the order of work | Written |
| [Tasks example](../examples/tasks/README.md) | A task tracker: table, form, select, menu, tooltips, toasts | Runs on Linux |

## Licence

This documentation is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation: anyone may read, share, translate and adapt it for non-commercial use, with attribution and under the same licence, and commercial use (a paid book, course or training built on it) needs a commercial licence ([COMMERCIAL-LICENSE.md](../../COMMERCIAL-LICENSE.md)). Dovy-UI's code will be licensed like the compiler, under the MIT License or the Apache License 2.0.
