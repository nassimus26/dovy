# Rendering

`render(mesh, camera, options)` draws a mesh on the CPU and returns an `image.Image` (RGBA, 8 bits a channel). It needs no GPU and gives the same pixels on every machine, which is what golden-image tests want.

## The camera

A `Camera` looks from `eye` at `target` with `up` as the up direction, with a vertical field of view `fovY` (radians) and `near` and `far` planes; `orthographic = true` with a view `height` gives a parallel projection.

- `Camera.of(mesh)` frames the whole mesh from a three-quarter view.
- `Camera.framing(sphere, yaw, pitch, margin)` frames a bounding sphere from a direction.
- `Camera.orbit(target, distance, yaw, pitch)` places the eye on a sphere around the target.

## Options

| Option | Default | Meaning |
|---|---|---|
| `width`, `height` | 512 | The image's size in pixels |
| `background` | `Rgba(250, 250, 250)` | Its colour; a transparent one gives a transparent image |
| `mode` | `DrawMode.Solid` | `Solid`, `Wireframe`, `Points`, or `SolidWireframe` (faces with their edges) |
| `shading` | `Shading.Pbr` | `Unlit` (base colour), `Lambert` (diffuse) or `Pbr` (Cook-Torrance: GGX distribution, Smith geometry, Schlick Fresnel) |
| `lights` | `Light.studio()` | Directional and point lights (`Light.point(position, color, intensity, range)`); `fromCamera` lights turn with the camera, as in a viewer |
| `ambient` | 0.25 | Light from everywhere, so that unlit sides are not black |
| `environment` | none | Light from the surroundings, `Environment.of(picture)`, in place of `ambient` |
| `showEnvironment` | false | Draw the environment behind the mesh, in place of `background` |
| `cullBackFaces` | false | Skip faces seen from behind (two-sided otherwise) |
| `smooth` | true | Interpolate vertex normals; faceted when false or when the mesh has none |
| `lineColor`, `pointColor`, `pointSize` | | Wireframe and point drawing |
| `samples` | 1 | Supersampling: 2 draws at twice the size and averages, 4 at four times |
| `model` | identity | A matrix applied to the mesh before drawing |

Shading is done in linear light and the result converted to sRGB; vertex colours stand in for the material's base colour, and a base colour texture multiplies it, sampled bilinear and repeated at the perspective-correct texture coordinate. Triangles are clipped at the near plane, rasterized with a depth buffer and perspective-correct interpolation, and edges shared by two triangles are filled exactly once, so there are no cracks or doubled pixels along them.

```kotlin dovy
import dovy3d.{render, Camera, RenderOptions, DrawMode, Shading}

let edges = render(mesh, Camera.of(mesh), RenderOptions(mode = DrawMode.SolidWireframe, shading = Shading.Lambert, samples = 2))
```

## Lights and surroundings

A light is directional (`direction` towards it) or a point light (`position`), in the camera's space when `fromCamera`, else in the world's. Point lights fall off with the square of the distance and, when they have a `range`, smoothly to nothing there, as glTF's punctual lights do. Every light adds Lambert's diffuse term, and with `Shading.Pbr` the Cook-Torrance specular term (GGX distribution, Smith geometry, Schlick's Fresnel) of the material's metallic and roughness.

`Environment.of(picture, intensity)` turns an equirectangular picture of the surroundings (twice as wide as high; u goes round from -z through +x, v from the top down) into image-based lighting, once: nine spherical harmonics of the light a diffuse surface gets, and the picture prefiltered for six roughnesses from mirror to fully rough, 64 by 32 texels each. Shading reads the harmonics at the normal and the prefiltered picture in the mirror direction, scaled by Karis's fit of the BRDF's integral (the split sum); a mirror shows the surroundings, a rough metal a blur of them. `Environment.uniform(color)` is the same light from everywhere. The GPU path (`Op.Scene`) is handed the same data and lights the model the same way.

```kotlin dovy
import dovy3d.{render, Camera, RenderOptions, Environment, Light, Vec3}
import image

let sky = Environment.of(image.read("sky.png")?)
let shot = render(mesh, Camera.of(mesh), RenderOptions(environment = sky, lights = [Light.point(Vec3(2, 3, 2), intensity = 8)]))
```

With `showEnvironment = true` the picture also shows behind the mesh, where it covers nothing, in each pixel's direction (`environment.background(direction)`). It is drawn from the sharpest of the environment's levels, 64 by 32 texels, so it looks soft: it is a setting for the mesh, not a photograph. The viewport draws it on the GPU too (Vulkan's scene pipeline, and the reference rasterizer's image on Metal and Direct3D 12).

## Screen shapes for other renderers

`project(mesh, camera, options)` does the same work up to the screen and stops there: it returns the visible triangles, each shaded with one colour and sorted from far to near, and the edges and points in screen coordinates. A renderer that fills polygons, a vector format for one, draws them in order (the painter's algorithm, which cannot draw faces that cut through each other). `Viewport3D` uses it for points; its surfaces and edges go to the GPU as `Op.Scene`, which has a depth buffer (see [The viewport](viewport.md)).

## Golden images

`expectGolden(img, name)` compares an image with `goldens/NAME` (the directory is `DOVY_GOLDENS`, `goldens` by default) and fails with the number of pixels that differ; a failing image is written to `goldens/failures/` beside it. `dovy test --update-goldens` writes the goldens instead. Its tolerance is per channel (6 levels by default) and a share of pixels allowed to miss (0.2%), so a change of floating-point order on another machine does not fail it. Dovy-3D's own goldens are a cube, a sphere, a metal sphere, a cube in wireframe, a textured cube, a metal sphere lit by a sky and the same sphere in front of it; `dovy3dui`'s are the viewport drawn on the CPU and on the GPU path.
