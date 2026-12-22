# Meshes

A `Mesh` is a value: copying one is cheap, and every operation returns a new mesh and leaves the old one as it was.

## What a mesh holds

| Field | Type | Meaning |
|---|---|---|
| `positions` | `List<Vec3>` | The vertices |
| `faces` | `List<Face>` | Triangles, three vertex indices each, counter-clockwise seen from the front |
| `colors` | `List<Rgba>` | One colour per vertex, or empty |
| `normals` | `List<Vec3>` | One unit normal per vertex, or empty |
| `uvs` | `List<Vec2>` | One texture coordinate per vertex, or empty; (0, 0) is the image's bottom-left corner |
| `materials` | `List<Material>` | At least one; the first is the mesh's own |
| `faceMaterials` | `List<Int>` | The material of each face, or empty for the first |
| `name` | `String` | Set from the file name by `load` |

Optional attributes are either empty or exactly as long as `positions`; `hasColors`, `hasNormals` and `hasUvs` say which. `validate()` checks the lengths, that every face names existing vertices and that no position is NaN.

A `Material` has a `baseColor` (sRGB, with alpha), `metallic` and `roughness` between 0 and 1, an `emissive` colour and an optional `baseColorTexture`: glTF's PBR metallic-roughness model, which the OBJ and PLY readers fill as closely as their files allow. A `Texture(name, image)` holds an `image.Image` and the file name it is stored under; it multiplies the base colour, read at the mesh's texture coordinates, bilinear and repeated (`texture.sample(uv)` gives the linear colour). See [Textures](formats.md#textures) for how each format stores it.

```kotlin dovy
import dovy3d.{Mesh, Face, Vec3, Rgba, Material}

let triangle = Mesh(
    positions = [Vec3(0, 0, 0), Vec3(1, 0, 0), Vec3(0, 1, 0)],
    faces = [Face(0, 1, 2)],
    colors = [Rgba(255, 0, 0), Rgba(0, 255, 0), Rgba(0, 0, 255)],
).withMaterial(Material(roughness = 0.8))
```

`cube(size)`, `sphere(radius, segments, rings)` and `plane(size)` build the usual shapes, with normals and texture coordinates.

## Vectors, quaternions and matrices

`Vec2`, `Vec3` and `Vec4` are `f64` values; `Vec3` has `+`, `-`, unary `-`, `* k` and `/ k`, `dot`, `cross`, `length`, `normalized()`, `distance`, `lerp`. `Quat` is a unit quaternion: `Quat.axisAngle(axis, angle)`, `Quat.euler(x, y, z)`, `Quat.between(a, b)`, `q * r`, `q.rotate(v)`, `q.slerp(r, t)`. `Mat4` is a 4×4 matrix stored by columns, as glTF and the GPU APIs store it: `translation`, `scaling`, `rotation(q)`, `lookAt`, `perspective`, `orthographic`, `a * b`, `point(p)`, `direction(d)`, `inverse()` (null when singular), `determinant()`.

A `Transform` is a translation, a rotation and a scale, applied in that order from the outside in, as a glTF node's:

```kotlin dovy
import dovy3d.{Transform, Quat, Vec3, radians}

let t = Transform(translation = Vec3(0, 1, 0), rotation = Quat.axisAngle(Vec3.Y, radians(90)), scale = Vec3(2, 2, 2))
let moved = mesh.transformed(t.matrix())
```

`transformed(m)` moves the positions by `m`, the normals by its inverse transpose, and turns the faces round when `m` mirrors, so that they still face out.

## Bounds, centring and normalising

`bounds()` is the axis-aligned `Box3` around the vertices; `boundingSphere()` a sphere around them all (Ritter's, within a few percent of the smallest). `centered()` moves the box's centre to the origin; `normalized(radius)` centres the mesh and scales it so that the bounding sphere has the radius given, 1 by default. `area()` is the surface's, `faceNormal(i)` and `faceArea(i)` a face's.

## Normals, welding, edges

- `withNormals()` computes smooth vertex normals from the faces, each face weighted by its area.
- `flatShaded()` gives every face its own three vertices, with the face's normal: the faceted look.
- `welded(eps)` merges vertices at the same position (within `eps`) and of the same colour: what an STL file, which repeats every corner, needs before smooth shading.
- `edges()` lists each edge once, as a pair of vertex indices.
- `merged(other)` appends another mesh, its materials included.

## Simplification

`simplify(faces)` reduces a mesh to at most `faces` triangles by vertex clustering: space is cut into a grid of cells, the vertices in each cell become one at their average position (and average colour and texture coordinate), and faces whose corners fall into fewer than three cells disappear. The size of the grid is found by bisection, so the result is the largest the grid can give under the target. It is fast and keeps the overall shape, not fine detail; `clustered(mesh, cells)` uses a grid of a given size directly.

## Bounds and picking

`mesh.bounds()` is the box around the mesh and `mesh.boundingSphere()` a sphere around it. To find what a ray meets, build a bounding volume hierarchy once with `mesh.bvh()` and call `cast(ray)` on it: the nearest `Hit`, with its face, point, normal and the weights of the face's vertices. `Ray.through(camera, x, y, width, height)` is the ray through a point of a rendered image, so `mesh.bvh().cast(Ray.through(camera, x + 0.5, y + 0.5, w, h))` names the face drawn at pixel (x, y). Scenes are picked the same way through a `ScenePicker` (see [Scenes](scenes.md)).
