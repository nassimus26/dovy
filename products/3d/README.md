# Dovy-3D

A 3D library for Dovy, beside the standard library rather than in it.

- `dovy3d` (this directory): meshes with colours, normals, texture coordinates and PBR materials with base colour textures; vectors, quaternions, matrices and transforms; bounds, normals, welding and simplification; PLY, OBJ with MTL, glTF 2.0 and GLB, and STL, read and written; a CPU rasterizer into an `image.Image`; golden-image tests. It depends on nothing but the standard library.
- `dovy3dui` ([`products/ui/`](products/ui/)): the `Viewport3D` component for Dovy-UI, orbited, panned and zoomed by mouse, touch and keys, drawn by the window's GPU renderer when it has one and by the CPU rasterizer otherwise.
- [`examples/viewer`](examples/viewer/src/main.dovy): a model viewer, `dovy run -p viewer -- model.glb`.

```kotlin dovy
import dovy3d.{load, render, Camera, RenderOptions}
import image

fun main(): Result<Unit> {
    let mesh = load("model.ply")?
        .normalized()
    image.writePng("model.png", render(mesh, Camera.of(mesh), RenderOptions(samples = 2)))?
    return Ok(())
}
```

The documentation is in [`docs/`](docs/README.md) and at [dovy.cc/dovy-3d](https://dovy.cc/dovy-3d/index.html). Tests: `dovy test` here and in `products/ui/`.

Licensed under the MIT License or the Apache License 2.0, at your option.
