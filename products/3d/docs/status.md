# Status

Dovy-3D is row 7.7 of the [roadmap](../../../spec/roadmap.md): about 85% done.

| Part | State | Tests |
|---|---|---|
| Meshes, vectors, quaternions, matrices, transforms, bounds, normals, welding, simplification | Done | `products/3d/src/mesh_test.dovy` |
| PLY binary and ASCII, read and written, trimesh's layout | Done | `ply_test.dovy`, `trimesh_test.dovy` |
| OBJ with MTL, glTF 2.0 and GLB, STL | Done | `formats_test.dovy`, `trimesh_test.dovy` |
| CPU rasterizer: depth buffer, Lambert and PBR, wireframe and points, supersampling | Done | `raster_test.dovy`, goldens of a cube and a sphere |
| Lights: directional and point lights (glTF's falloff), any number on the CPU and eight on the GPU; PBR metallic-roughness on both; image-based lighting from an environment picture | Done; the GPU path matches the CPU and the reference rasterizer | `environment_test.dovy`, golden of a metal sphere in a sky, `products/3d/ui/src/gpu_test.dovy` |
| Scenes: node trees with transforms or matrices, instancing, animations (linear, step, cubic spline); glTF and GLB scenes read and written; `SceneViewport3D`, one GPU buffer per mesh however many nodes show it | Done; checked against trimesh both ways | `scene_test.dovy`, golden of an instanced table, `products/3d/ui/src/viewport_test.dovy` |
| Picking: rays through pixels, boxes, spheres, triangles; a bounding volume hierarchy per mesh; scenes picked by instance; `onPick` on both viewports | Done; rays agree with the rasterizer's coverage, the hierarchy with testing every face | `pick_test.dovy`, `products/3d/ui/src/viewport_test.dovy` |
| Textures: MTL `map_Kd`, PLY `TextureFile`, glTF images read and written; sampled by the CPU rasterizer and by the GPU scene path | Done; checked against trimesh both ways | `textures_test.dovy`, golden of a textured cube, `products/ui/vulkan/src/scene_test.dovy` |
| `Viewport3D`: orbit, pan and zoom by mouse, touch and keys | Done | `products/3d/ui/src/viewport_test.dovy` |
| The viewport on a GPU window: `Op.Scene`, drawn by Vulkan's scene pipeline with a depth buffer and per-pixel shading | Done; Vulkan checked on lavapipe; Metal and Direct3D 12 draw the reference rasterizer's image | `products/3d/ui/src/gpu_test.dovy`, `products/ui/vulkan/src/scene_test.dovy`, `products/ui/core/src/scene_test.dovy` |
| On the package registry: `dovy3d` 0.1.0 (tag `3d/v0.1.0`) | Published; `dovy add dovy3d` checked from an empty project | — |
| Model viewer | Runs on Linux (X11, Vulkan or CPU) | `products/3d/examples/viewer` |

Left:

- Publishing `dovy3dui` to the registry, once its dependencies (`ui`) are published by version.
- A scene pipeline in products/ui/metal and products/ui/d3d12 (they draw the reference rasterizer's image of a scene for now).
- The viewport checked on a Mac's Metal renderer and on Windows.

`dovy test` in `3d` and `products/3d/ui` runs the suite; `cargo test -p dovy_cli --test build the_3d_packages` runs both from the compiler's tests, and `DOVY_MODULES=3d` selects them.
