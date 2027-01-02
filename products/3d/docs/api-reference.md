# API reference

Every public declaration of the `dovy3d` and `dovy3dui` packages. Lengths are `f64`, angles radians, colours sRGB bytes.

## `dovy3d`: values

| Declaration | Members |
|---|---|
| `value Vec2(x, y)` | `+`, `-`, `* k`; `ZERO` |
| `value Vec3(x, y, z)` | `+`, `-`, unary `-`, `* k`, `/ k`; `ZERO`, `ONE`, `X`, `Y`, `Z`; `scaled(v)`, `dot(v)`, `cross(v)`, `length`, `lengthSquared`, `normalized()`, `distance(v)`, `lerp(v, t)`, `least(v)`, `most(v)`, `near(v, eps)` |
| `value Vec4(x, y, z, w)` | |
| `value Quat(x, y, z, w)` | `*`; `IDENTITY`; `axisAngle(axis, angle)`, `euler(x, y, z)`, `between(from, to)`; `normalized()`, `conjugate()`, `rotate(v)`, `slerp(q, t)` |
| `value Mat4(m: List<f64>)` | Column-major; `*`; `identity()`, `translation(t)`, `scaling(s)`, `rotation(q)`, `lookAt(eye, target, up)`, `perspective(fovY, aspect, near, far)`, `orthographic(l, r, b, t, near, far)`; `at(row, column)`, `point(p)`, `direction(d)`, `clip(p): Vec4`, `transposed()`, `determinant()`, `inverse(): Mat4?`, `near(m, eps)` |
| `value Transform(translation, rotation, scale)` | `IDENTITY`; `matrix()`, `point(p)`, `compose(inner)` |
| `fun radians(degrees): f64` | |
| `value Rgba(r, g, b, a = 255)` | `WHITE`, `BLACK`, `GREY`; `of(r, g, b, a)` from 0–1 components; `unitComponents(): Vec4`, `hex()` |
| `value Face(a, b, c)` | Vertex indices, counter-clockwise from the front |
| `value Material(name, baseColor, metallic, roughness, emissive, baseColorTexture: Texture? = null)` | glTF's PBR metallic-roughness |
| `value Texture(name, image: image.Image? = null)` | `sample(uv): Vec4` (linear, bilinear, repeated; origin bottom left), `digest()` |
| `fun withTextureFiles(mesh): Mesh` | Textures renamed to the unique `.png` file names the writers use |
| `value Box3(min, max)` | `EMPTY`; `isEmpty`, `center`, `size`, `diagonal`; `including(p)`, `union(b)`, `contains(p)`, `corners()`, `transformed(m)` |
| `value Sphere(center, radius)` | `contains(p, eps)` |
| `value MeshError(detail) : Error` | `message` is `dovy3d: DETAIL` |

## `dovy3d`: meshes

`value Mesh(positions, faces, colors, normals, uvs, materials, faceMaterials, name)`

| Member | Gives |
|---|---|
| `vertexCount`, `faceCount`, `hasColors`, `hasNormals`, `hasUvs` | Sizes and which attributes are present |
| `material`, `materialOf(face)` | The first material, a face's material |
| `withMaterial(m)`, `withColor(c)` | One material for every face, one colour for every vertex |
| `validate(): Result<Unit, MeshError>` | Lengths, indices and NaNs checked |
| `bounds(): Box3`, `boundingSphere(): Sphere` | Bounds |
| `transformed(m: Mat4)`, `centered()`, `normalized(radius = 1)` | Moved copies |
| `faceNormal(i)`, `faceArea(i)`, `area()` | Geometry |
| `withNormals()`, `flatShaded()` | Smooth or faceted normals |
| `welded(eps)`, `merged(other)`, `edges()` | Topology |
| `simplify(faces)` | At most `faces` triangles, by vertex clustering |

`cube(size = 1)`, `sphere(radius = 1, segments = 32, rings = 16)`, `plane(size = 1)`; `clustered(mesh, cells)`, `simplified(mesh, faces)`.

## `dovy3d`: formats

| Format | Functions |
|---|---|
| Any | `enum MeshFormat { Ply, Obj, Gltf, Glb, Stl }` with `of(path)`; `load(path)`, `save(path, mesh)`, `decode(bytes, format)`; `loadScene(path)`, `saveScene(path, scene)` |
| PLY | `enum PlyFormat { Ascii, BinaryLittleEndian, BinaryBigEndian }`; `decodePly(bytes)`, `encodePly(mesh, format)`, `readPly(path)`, `writePly(path, mesh, format)` |
| OBJ | `value ObjFiles(obj, mtl, mtlName)`; `decodeObj(obj, mtl = "")`, `decodeMtl(text): Map<String, Material>`, `encodeObj(mesh, mtlName): ObjFiles`, `readObj(path)`, `writeObj(path, mesh)` |
| glTF | `decodeGlb(bytes)`, `decodeGltf(text, resolve)`, `encodeGlb(mesh): Bytes`, `encodeGltf(mesh): String`, `readGlb`, `readGltf`, `writeGlb`, `writeGltf`; scenes: `decodeGlbScene(bytes, resolve)`, `decodeGltfScene(text, resolve)`, `encodeGlbScene(scene)`, `encodeGltfScene(scene)` |
| STL | `decodeStl(bytes)`, `encodeStl(mesh, ascii = false)`, `readStl(path)`, `writeStl(path, mesh, ascii)` |

Decoders return `Result<Mesh, MeshError>`; file functions `Result<_, any Error>`.

## `dovy3d`: scenes

| Declaration | Meaning |
|---|---|
| `value Scene(meshes, nodes, roots, animations, name)` | `of(mesh)`, `addingMesh(mesh)`, `adding(node, parent)`, `validate()`, `worldMatrices()`, `instances()`, `flattened(): Mesh`, `bounds()`, `at(index, time, looping = false): Scene` |
| `value Node(name, transform, matrix: Mat4? = null, mesh: Int? = null, children)` | `local(): Mat4` |
| `value Instance(mesh, node, matrix)` | A mesh placed by a node |
| `value Animation(name, channels)` | `duration` |
| `value Channel(node, property, times, values, interpolation = Linear)` | `width`, `sample(time): List<f64>` |
| `enum AnimatedProperty { Translation, Rotation, Scale }`, `enum Interpolation { Linear, Step, CubicSpline }` | |

See [Scenes](scenes.md).

## `dovy3d`: picking

| Declaration | Meaning |
|---|---|
| `value Ray(origin, direction)` | `through(camera, x, y, width, height)` (a pixel's ray), `at(t)`, `transformed(m)`, `hits(box): (f64, f64)?`, `hitsSphere(sphere): f64?`, `hitsTriangle(a, b, c): (t, u, v)?` |
| `value Hit(t, face, point, normal, u, v)` | Where a ray meets a mesh; the normal faces the ray |
| `class Bvh` | `of(mesh)`, `cast(ray, maxT): Hit?`, `candidates(ray)`, `nodeCount`, `bounds`, `LEAF` (4 faces a leaf) |
| `mesh.bvh()`, `mesh.cast(ray)` | Extensions of `Mesh` |
| `value SceneHit(node, mesh, hit)`, `class ScenePicker` | `ScenePicker.of(scene)`, `posed(scene)` (same meshes, new pose), `cast(ray)`; `scene.cast(ray)` |

## `dovy3d`: rendering

| Declaration | Meaning |
|---|---|
| `value Camera(eye, target, up, fovY, near, far, orthographic, height)` | `orbit(...)`, `framing(sphere, yaw, pitch, margin)`, `of(mesh)`; `view()`, `projection(aspect)`, `forward` |
| `value Light(direction, color, intensity, fromCamera, position: Vec3? = null, range = 0)` | `studio()`: a key and a fill light; `point(position, color, intensity, range)`: a point light in the world |
| `value Environment(irradiance, levels, levelCount, intensity)` | `of(picture, intensity = 1, levels = 6)`, `uniform(color, intensity)`; `diffuse(n): Vec3`, `specular(d, rough): Vec3`, `background(d): Vec3` (linear, world directions) |
| `fun environmentBrdf(rough, ndv): (f64, f64)` | Karis's fit of the split sum: scale and bias of F0 |
| `enum Shading { Unlit, Lambert, Pbr }`, `enum DrawMode { Solid, Wireframe, Points, SolidWireframe }` | |
| `value RenderOptions(...)` | See [Rendering](rendering.md) |
| `fun render(mesh, camera, options): image.Image` | The CPU rasterizer |
| `fun project(mesh, camera, options): ScreenShapes` | `ScreenTriangle(a, b, c, depth, color)` and `ScreenLine(a, b, depth, color)` from far to near |
| `srgbToLinear(c)`, `linearToSrgb(c)` | Transfer functions |
| `value ImageDifference(pixels, largest)`, `imageDifference(a, b, tolerance)`, `expectGolden(img, name, tolerance, misses)` | Golden images |

## `dovy3dui`

| Declaration | Meaning |
|---|---|
| `@View fun Viewport3D(mesh, camera: State<OrbitCamera>, label = "3D view", options = RenderOptions(), renderer = ViewportRenderer.Auto, maxTriangles = 20000, modifier)` | See [The viewport](viewport.md) |
| `@View fun SceneViewport3D(scene, camera, ...)` | The same parameters with a `Scene`; see [Scenes](scenes.md) |
| `onPick` (both viewports) | `(Hit?) -> Unit` for `Viewport3D`, `(SceneHit?) -> Unit` for `SceneViewport3D`; `PICK_SLOP_DP` |
| `value OrbitCamera(target, distance, yaw, pitch, fovY)` | `framing(mesh)`, `framingScene(scene)`, `camera()`, `orbited(dx, dy)`, `panned(dx, dy)`, `zoomed(factor)` |
| `enum ViewportRenderer { Auto, Cpu, Gpu }` | |
| `const ORBIT_PER_DP` | Radians of orbit per dp dragged (0.01) |
