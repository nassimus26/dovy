# Rendering

Dovy-UI owns the whole path from the component tree to the pixels, so layout, text and pixels are the same on every platform and tested once.

> **Planned.** Dovy-UI is specified ([chapter 30 of the specification](../../../spec/30-user-interfaces.md)) and not built yet. The examples on this page show the toolkit as it is designed; they do not compile yet.

## The pipeline

| Stage | What it does |
|---|---|
| Layout | Measures and places components in one pass with constraints in, sizes out; results are cached and recomputed only below a change |
| Display list | Each component records drawing commands (paths, text runs, images, shadows, clips, effects) into a list kept between frames |
| Rasterization | A GPU renderer turns the lists into pixels: Metal on Apple systems, Direct3D 12 on Windows, Vulkan on Linux and Android, WebGPU on the web with WebGL 2 where WebGPU is missing; a CPU rasterizer for headless runs and tests |
| 3D scenes | `Op.Scene` holds meshes, their matrices, materials and textures, directional and point lights, and image-based lighting (`SceneEnvironment`, optionally drawn as the background with `showEnvironment`); it is drawn with a depth buffer of its own and per-pixel shading, by Vulkan's scene pipeline or, elsewhere, by the reference rasterizer (`products/ui/core/src/scene.dovy`), whose image the other back ends draw. Dovy-3D's `Viewport3D` draws through it |
| Text | Shaping by the toolkit's own shaper (Arabic, the Indic scripts, Khmer and Myanmar as HarfBuzz shapes them), bidirectional text and line breaking by the Unicode algorithms of the standard library, glyphs from system fonts with bundled fallbacks, cached in an atlas |
| Composition | Layers for scrolling, animation and video, composed on the GPU at the display's refresh rate, with frame pacing that keeps work off the frame's critical path |

## Shared with Dovy-AI

The renderer shares its GPU layer with `@Kernel` and the `gpu` package of [Dovy-AI](../../../ai/docs/gpu.md), so a chart or an image filter written as a kernel draws straight into the interface. Metal comes from Dovy-AI; Vulkan, Direct3D 12 and WebGPU are built for the renderer and reused by `@Kernel`.

## Performance targets

Gated like the compiler's other performance targets:

| Measure | Target |
|---|---|
| Scrolling a long list on a mid-range phone | 120 frames a second |
| First frame after start, desktop | Within 100 ms |
| A desktop application of moderate size | Under 15 MB |
| Runtime and toolkit on the web, compressed, before the application's code | Under 1.5 MB |


## Memory

Dovy-UI keeps one flat tree per window, about 64 bytes per element on screen, with layout and accessibility stored in it rather than in extra trees, and frees what leaves the screen at once, with no garbage collector. Being able to reach any element costs nothing until code asks: a handle is a 16-byte value, not an object kept per element. Lazy lists keep one screen of margin, images are decoded at the size they are shown, and caches shrink when the system runs low. An empty application stays under 20 MB, and application tests can check memory and leaks:

```kotlin dovy preview
test "closing the editor frees it" {
    let app = launch()
    app.checkLeaks {
        app("Open editor").click()
        app("Close").click()
    }
    expect(app.memory).toStayBelow(80.mb)
}
```

See [30.13 of the specification](../../../spec/30-user-interfaces.md#3013-memory).

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-UI's documentation.
