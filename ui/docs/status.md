# Status

Dovy-UI, step 5.5 of the [roadmap](../../spec/roadmap.md), is being built (checked on 2026-12-16). It is fully specified in [chapter 30](../../spec/30-user-interfaces.md), with the [user interfaces guide](../../docs/19-user-interfaces.md) and the [Dovy-UI tutorial](../../tutorials/14-user-interfaces.md) written against the design. Its core, `ui/core` (the `ui` package), runs headless, and every one of its tests runs in a plain `dovy test`; the first window is the Linux shell on X11, `ui/shell-linux`, with no GPU yet.

## Works today

| Feature | Where | Tested by |
|---|---|---|
| The element arena (30.13): one record per element in columns, 56 bytes, indices with generations, slots given back when elements leave | `ui/core/src/arena.dovy` | `arena_test.dovy`, the memory tests of `components_test.dovy` |
| Components with `@View`, identity by (component, key or count) inside the enclosing component, `key(k) { }`, moves that keep state and focus (the `Mail` example across size classes), reruns of the smallest component that read a change, children with equal arguments skipped | `ui/core/src/scope.dovy`, `window.dovy` | `components_test.dovy` |
| `state`, `derived`, `onAppear`, `onChange`, `onDispose`, `task` (on the UI fiber, dropped when the component leaves) | `ui/core/src/state.dovy`, `scope.dovy` | `components_test.dovy` |
| Layout with constraints: `Row`, `Column` (gaps, alignment, weights), `Stack`, `Grid` (fixed, `auto` and fraction tracks, spans, placed cells), `Flow`, `Scroll`, `Split`, `Adaptive` by size class, padding and sizes as modifiers, right-to-left mirroring, `onLayout` with state changes laid out again in the same frame and loops reported after four passes | `ui/core/src/layout.dovy` | `layout_test.dovy` |
| Focus (30.9): Tab order from the source, `FocusGroup` with local `focusOrder`, composite roles and `Tab.Single` as one stop with the last member remembered, arrows by row, column and grid cell (mirrored under right-to-left), autofocus that never steals, focus that moves on when its element leaves or is disabled, Enter and Escape to default and cancel buttons | `ui/core/src/focus.dovy` | `focus_test.dovy` |
| Direct manipulation (30.10): `find` with `byId`, `byRole`, `byLabel`, `byText`, `byPart`, `byView`, combined with `+`, `inside`, `containing`; strict actions on queries; handles that follow identity; `focus`, `click`, `type`, `setText`, `enable`, `disable`, `hide`, `reveal`, `bounds`, `item`, `cell(row, column)`; overrides (`setOverride`, `clearOverrides`); rules that apply to elements built later; secure fields unreadable through found handles | `ui/core/src/query.dovy` | `query_test.dovy`, `focus_test.dovy` |
| Commands and shortcuts (30.9): `commands(...)` with `Mod`, `Shift` and `Alt`, run from the focused element up the tree, keys owned by the focused element first, duplicates reported; modal `Dialog` that traps Tab, closes on Escape and gives focus back to what opened it | `ui/core/src/commands.dovy`, `focus.dovy` | `commands_test.dovy` |
| Lazy containers (30.4, 30.10, 30.13): `LazyColumn`, `LazyRow`, `LazyGrid` keyed by the program, building the viewport and one viewport each side (a million rows build the same elements as a hundred), the scroll position kept as an anchor item that stays put when items are added above it, the focused item kept built, state the program changed in an item kept when the item is recycled (within a budget), `item(index)`, `itemByKey(key)`, `cell(row, column)`, `scrollTo`, `scrollBy` and arrow keys that build what they reach, lazy search by labels declared from the data (`label = { ... }`) | `ui/core/src/lazy.dovy` | `lazy_test.dovy` |
| The display list and the CPU reference rasterizer (30.3): a frame as a flat list of fills, strokes, text and clips; drawn in integer arithmetic so every machine gets the same pixels; scrolls and lazy containers clip; the keyboard's focus drawn as a ring; text in a bundled 5 by 7 pixel font until shaping lands; PNG files written and read | `ui/core/src/render.dovy`, `font.dovy` | `render_test.dovy` |
| Golden images (30.12): `expect(screen).toMatchGolden("name.png")` and the same for one element, with `mask = [...]`; `dovy test --update-goldens` writes them under `goldens/`, and a mismatch writes the image drawn and a difference image under `goldens/failures/` | `ui/core/src/testing.dovy` | `render_test.dovy` |
| Themes and ambient values (30.2, 30.5): `Theme` with light, dark and high-contrast palettes, read through `theme()`; `window.setTheme(...)` restyles the window; `provide(value) { }` and `ambient<T>()` (or `ambientOr`), with readers run again when a provided value changes, and a missing provider reported with the component's name; `ErrorBoundary` that shows its fallback when its content fails while the rest of the window keeps working | `ui/core/src/theme.dovy` | `theme_test.dovy`, `render_test.dovy` |
| The router (30.11, Navigation): routes are the program's own `enum` or values, the back stack is state; `router(start)`, `Routes(router) { route -> ... }`, `go` and `back`; a covered route is dehydrated (its elements freed) while the state its program changed and its focus are kept by identity and given back on return; a route left by Back is gone with its state | `ui/core/src/router.dovy` | `router_test.dovy` |
| Forms (30.11, Forms): `form { Value(...) }` binds a form to a value of the program's type, checked by the validation annotations of 24.1 (`@Range`, `@Length`, `@Email`...); `FormField(form, "field") { }` shows the field's error under it, as an alert, once the field changed or a submission was tried; `form.submit { value -> }` runs only on a valid value, and otherwise focuses the first field in error | `ui/core/src/form.dovy` | `form_test.dovy` |
| The accessibility audit (30.12): `window.audit()` and `expect(screen).toPassAudit()` check labels, tap targets of 44 by 44 dp, text and focus-ring contrast (WCAG 4.5:1 and 3:1) in the current theme, and a Tab order that runs against the reading order; `toMeet(Guideline...)` checks one, `toHaveFocusOrderMatchingLayout()` names the element out of order | `ui/core/src/audit.dovy` | `audit_test.dovy` |
| Animation (30.5): `animate(target, motion)` with tweens (linear and eased) and springs, on the window's clock, which tests step with `screen.advance(ms)`; only the components that read an animated value run again, and the reduced-motion setting jumps to the end | `ui/core/src/animate.dovy` | `animate_test.dovy` |
| Standard controls (30.5): `Switch`, `Slider` (on a step grid), `RadioGroup` (one Tab stop, arrows choose), `ProgressBar`, `Tabs` with their panels, `Link`; each with its role, its keys and its drawing, read and set through handles with `checked`, `value`, `setValue` and `select(index)` | `ui/core/src/controls.dovy` | `controls_test.dovy`, the `controls.png` golden |
| One input path (30.9, 30.12): every event, from a test or a real window, is an `InputEvent` (pointer down, move and up, wheel, key, text, resize) given to `window.dispatch`; hit testing finds the topmost element and stops at a modal; buttons press on release over the same element, sliders follow a drag, the wheel scrolls the container under the pointer; `screen.tap(handle)` goes through the same path | `ui/core/src/input.dovy` | `input_test.dovy` |
| The Linux shell (30.3, 30.12): an X11 window that shows the reference rasterizer's frames, turns X events into the input path above, resizes and closes; `uishell.run(...)` and `openWindow(...)`; application tests that open the real window and click and type through the X server's own input (XTest), with the screen read back and compared to the rasterizer's pixels; they run under Xvfb in the cloud and skip without a display | `ui/shell-linux` (package `uishell`) | `shell_test.dovy` |
| Component tests (30.12): `render { }` with size and direction, run to idle before every action and expectation, `expect(...)` with `toFindOne`, `toFind(n)`, `toHaveText`, `toBeDisabled`, `toBeFocused`, `toHaveBounds` and more, `tabOrder()`, `pressTab()`, `pressArrow()`, rerun counts and the memory report | `ui/core/src/testing.dovy` | every test above |

**Bootstrap, on purpose.** `@View` works today by wrapping each component (chapter 13's annotations that act). Each call of a component, built-in or the program's own, has its own identity from its call site (`@CallSite` and `call.site`, 13.2), so an element keeps its state and focus when a sibling before it comes or goes, and the only call of a component in each arm of an `if`, `match` or `Adaptive` is one place (30.2); the rest of the compiler pass of the [implementation design](#order-of-work) brings typed handles (`byType<T>()`, `ref<T>()`) and the compile-time checks of 30.11. Until then text is measured with a fixed advance per character (7 dp at the body size), so layouts are exact and the same everywhere; shaping with HarfBuzz replaces it. `override { }` is spelled `setOverride(...)` and `show()` is `reveal()`, because `override` is a keyword and `show()` is every type's text.

## Order of work

The build follows the implementation design's milestones: M0 and M1 (the arena, scopes, state, layout and component tests) and the first half of M3 (queries, handles, overrides, rules, focus) are in, with commands, focus traps and the lazy containers of M4 (sizes kept per line visited, and `Reach.Scroll` for containers without labels, still to come); the display list, the CPU reference rasterizer and golden images of M5 are in too; the call sites of the `@View` pass (M2), the standard controls, one input path and the Linux shell on X11 with application tests (M7) are in too; next come typed handles and the compile-time checks of 30.11, Wayland, and text shaping. Everything before the GPU backends runs in the cloud with no GPU.

| Stage | What | Needs |
|---|---|---|
| First | One application, unchanged, on macOS, Windows, Linux and the web, with the same pixels in its golden tests | The GPU renderer (Metal, Direct3D 12, Vulkan, WebGPU), layout, text, accessibility on the desktop; the `wasm32-web` target of Phase 7 for the web half |
| Second | The same application on iOS and Android | The iOS and Android application targets and the Gradle plugin, built with the toolkit's mobile shells |

## What it builds on

| Needs | From |
|---|---|
| `wasm32-web` and JavaScript interop | Phase 7 of the roadmap |
| iOS and Android application targets and the Gradle plugin | Built in Phase 5 with the toolkit's mobile shells |
| GPU access to Metal, Vulkan, Direct3D 12 and WebGPU | Shared with `@Kernel`: Metal from Dovy-AI, the others built for the renderer |
| Text shaping, Unicode segmentation, locales | The standard library (done) |
| Fibers on the UI thread, structured concurrency, shareability | The language (done) |

## Done when

In both stages, the application adapts from a phone to a desktop window, passes the accessibility checks, and meets the frame-rate, start-up and size targets of [Rendering](rendering.md#performance-targets).


---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
