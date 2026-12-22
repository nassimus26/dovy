# Formats

Every format is read from bytes or text with `decodeX` and written with `encodeX`, and from files with `readX` and `writeX`; `load` and `save` choose by extension, and `decode(bytes, format)` by `MeshFormat`. Errors are `MeshError` values whose message starts with `dovy3d:` and says what was wrong.

| Format | Extensions | Read | Written |
|---|---|---|---|
| PLY | `.ply` | ASCII, binary little-endian and big-endian; any element and property layout; colours as bytes or floats; texture coordinates as `s`/`t`, `u`/`v` or `texture_u`/`texture_v`; faces as `vertex_indices` or `vertex_index`, polygons cut into fans; other elements skipped | trimesh's layout: `float x y z`, `nx ny nz`, `uchar red green blue alpha`, `float s t`, `list uchar int vertex_indices`, binary little-endian by default or ASCII |
| OBJ | `.obj` with `.mtl` | `v` (with the common `v x y z r g b` colour extension), `vt`, `vn`, faces in every form with negative indices, polygons as fans, `usemtl`, `mtllib` read from beside the file | positions, colours, texture coordinates, normals, one `usemtl` group per material, and its MTL |
| MTL | `.mtl` | `Kd`, `d` and `Tr`, `Ke`, `Pm` and `Pr` (the PBR extension), `Ns` mapped to roughness | `Kd`, `d`, `Ke`, `Pm`, `Pr`, `Ns` |
| glTF 2.0 | `.gltf`, `.glb` | every mesh of the default scene with node transforms (matrices or translation, rotation, scale) applied; triangles, strips and fans; every accessor type, normalized integers and strides; `POSITION`, `NORMAL`, `TEXCOORD_0`, `COLOR_0`; PBR metallic-roughness factors; buffers embedded, in a GLB's binary chunk, as data URIs or (for `.gltf`) in files beside it | one mesh, one primitive per material, `POSITION` with its bounds, `NORMAL`, `TEXCOORD_0`, `COLOR_0`, 32-bit indices, materials with their base colour, metallic, roughness and emission; GLB with its binary chunk, `.gltf` with the buffer as a data URI |
| STL | `.stl` | binary and ASCII, vertices welded | binary, or ASCII |

Textures are not read or written yet: texture coordinates are kept, image references are not.

## Checked against trimesh

The tests read files written by Python's trimesh (an icosphere as binary and ASCII PLY, a coloured box as GLB, in `3d/testdata`), and the files Dovy-3D writes were read back by trimesh with the same vertices, faces, area and materials. Each format also has round-trip tests: a mesh written and read back is the mesh written, to `f32` precision for the binary formats.

```kotlin dovy
import dovy3d.{readPly, writePly, PlyFormat, encodeObj}

let mesh = readPly("scan.ply")?
writePly("scan-ascii.ply", mesh, PlyFormat.Ascii)?
let files = encodeObj(mesh, mtlName = "scan.mtl")
fs.writeText("scan.obj", files.obj)?
fs.writeText("scan.mtl", files.mtl)?
```
