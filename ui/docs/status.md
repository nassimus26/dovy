# Status

Dovy-UI, step 5.5 of the [roadmap](../../spec/roadmap.md), is planned: 0% is built (checked on 2026-12-15). It is fully specified in [chapter 30](../../spec/30-user-interfaces.md), with the [user interfaces guide](../../docs/19-user-interfaces.md) and the [Dovy-UI tutorial](../../tutorials/14-user-interfaces.md) written against the design.

## Order of work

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
