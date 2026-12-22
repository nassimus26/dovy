# Status

Dovy-3D is row 7.6 of the [roadmap](../../spec/roadmap.md): about 85% done.

| Part | State | Tests |
|---|---|---|
| Meshes, vectors, quaternions, matrices, transforms, bounds, normals, welding, simplification | Done | `3d/src/mesh_test.dovy` |
| PLY binary and ASCII, read and written, trimesh's layout | Done | `ply_test.dovy`, `trimesh_test.dovy` |
| OBJ with MTL, glTF 2.0 and GLB, STL | Done | `formats_test.dovy`, `trimesh_test.dovy` |
| CPU rasterizer: depth buffer, Lambert and PBR, wireframe and points, supersampling | Done | `raster_test.dovy`, goldens of a cube and a sphere |
| `Viewport3D`: orbit, pan and zoom by mouse, touch and keys | Done | `3d/ui/src/viewport_test.dovy` |
| The viewport on a GPU window: depth-sorted polygons through Dovy-UI's renderer | Done; Vulkan checked on lavapipe, Metal not yet on a Mac | `3d/ui/src/gpu_test.dovy` |
| Model viewer | Runs on Linux (X11, Vulkan or CPU) | `3d/examples/viewer` |

Left:

- Textures: images referenced by MTL and glTF materials, read, written and sampled.
- A depth-buffered mesh pipeline in the GPU back ends, with per-pixel shading, in place of depth-sorted polygons (which mis-order intersecting faces).
- The viewport checked on a Mac's Metal renderer and on Windows.

`dovy test` in `3d` and `3d/ui` runs the suite; `cargo test -p dovy_cli --test build the_3d_packages` runs both from the compiler's tests, and `DOVY_MODULES=3d` selects them.
