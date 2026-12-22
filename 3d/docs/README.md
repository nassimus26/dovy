# Dovy-3D documentation

The documentation of Dovy-3D, the 3D library of the Dovy ecosystem: meshes and their transforms, the PLY, OBJ, glTF and STL formats, a CPU rasterizer, and the `Viewport3D` widget for [Dovy-UI](../../ui/docs/README.md). It is row 7.6 of the [roadmap](../../spec/roadmap.md). The same pages are on the website at [dovy.cc/dovy-3d](https://dovy.cc/dovy-3d/index.html).

Dovy-3D is its own dependency, not part of the standard library: a program adds the `dovy3d` package, and `dovy3dui` for the widget, as it adds `ui`. The core package depends on nothing but the standard library; only `dovy3dui` depends on Dovy-UI.

| Part | Covers | Status |
|---|---|---|
| [Getting started](getting-started.md) | Adding the packages, loading a file, rendering a picture, a viewer window | Works |
| [Meshes](meshes.md) | Vertices, faces, colours, normals, texture coordinates, materials, transforms, bounds, simplification | Works |
| [Formats](formats.md) | PLY, OBJ with MTL, glTF 2.0 and GLB, STL: what is read and written | Works |
| [Rendering](rendering.md) | Cameras, lights, shading, draw modes, golden images | Works |
| [The viewport](viewport.md) | `Viewport3D` in a Dovy-UI window, its input and its GPU and CPU paths | Works |
| [API reference](api-reference.md) | Every public type and function of `dovy3d` and `dovy3dui` | Works |
| [Status](status.md) | What is done, what is tested, what is left | Written |
| [Model viewer](../examples/viewer/src/main.dovy) | A window that opens a mesh file and shows it | Runs on Linux |

## Licence

This documentation is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like Dovy's specification and documentation: anyone may read, share, translate and adapt it for non-commercial use, with attribution and under the same licence, and commercial use (a paid book, course or training built on it) needs a commercial licence ([COMMERCIAL-LICENSE.md](../../COMMERCIAL-LICENSE.md)). Dovy-3D's code is licensed like the compiler, under the MIT License or the Apache License 2.0.
