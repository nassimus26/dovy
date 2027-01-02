# Getting started

Dovy-3D is two packages: `dovy3d`, the meshes, formats and rasterizer, which needs only the standard library, and `dovy3dui`, the `Viewport3D` widget for Dovy-UI.

## Adding the packages

From the package registry (`dovy3dui` follows when its own dependencies are published, as Dovy-UI's other sub-packages):

```toml
[dependencies]
dovy3d = "0.5"
```

`dovy add dovy3d` writes that line and locks the version.

From a clone of the repository, by path:

```toml
[dependencies]
dovy3d = { path = "../dovy/products/3d" }
dovy3dui = { path = "../dovy/products/3d/ui" }
```

A first program, to check the package is there: it makes a cube, casts a ray at it and writes it as a GLB file.

```kotlin dovy
import dovy3d.*

fun main(): Result<Unit> {
    let box = cube(2)
    print("${box.vertexCount} vertices, ${box.faceCount} faces, area ${box.area()}")
    let hit = box.cast(Ray(Vec3(0, 0, 5), Vec3(0, 0, -1)))
    print("the ray meets the cube at z = ${hit?.point?.z ?? 0.0}")
    save("cube.glb", box)?
    return Ok(())
}
```

## Loading, changing and saving a mesh

`load` picks the format from the file's extension (`.ply`, `.obj`, `.gltf`, `.glb`, `.stl`) and `save` writes it the same way, so converting a file is two lines:

```kotlin dovy
import dovy3d.{load, save}

fun main(): Result<Unit> {
    let mesh = load("scan.ply")?
    print("${mesh.vertexCount} vertices, ${mesh.faceCount} faces, area ${mesh.area()}")
    let small = mesh.normalized().simplify(5000)
    save("scan.glb", small)?
    return Ok(())
}
```

`normalized()` centres the mesh on the origin and scales it into the unit sphere; `simplify(5000)` reduces it to at most 5,000 triangles by vertex clustering, keeping colours and texture coordinates.

## Rendering a picture

`render` draws a mesh on the CPU into an `image.Image`, which the standard library writes as PNG:

```kotlin dovy
import image
import dovy3d.{sphere, render, Camera, RenderOptions, Material, Rgba}

fun main(): Result<Unit> {
    let ball = sphere(1, 48, 24).withMaterial(Material(baseColor = Rgba(220, 170, 60), metallic = 1, roughness = 0.3))
    let picture = render(ball, Camera.of(ball), RenderOptions(width = 640, height = 480, samples = 2))
    image.writePng("ball.png", picture)?
    return Ok(())
}
```

`Camera.of(mesh)` frames the whole mesh from a three-quarter view; `samples = 2` draws at twice the size and averages, which smooths the edges.

## A viewer window

With `dovy3dui` and a shell, a mesh goes into a window that the person turns with the mouse, a finger or the keys:

```kotlin dovy
import dovy.ui.{state, Modifier}
import dovy.ui.shell
import dovy3d.{load}
import dovy3dui.{Viewport3D, OrbitCamera}

fun main(args: List<String>): Result<Unit> {
    let mesh = load(args[0])?
    uishell.run("Viewer", width = 900, height = 640) {
        let camera = state(OrbitCamera.framing(mesh))
        Viewport3D(mesh, camera, modifier = Modifier.fill())
    }?
    return Ok(())
}
```

The repository's [model viewer](../examples/viewer/src/main.dovy) adds the mesh's name, its size and a choice of draw mode:

```bash
dovy run -p viewer -- products/3d/testdata/trimesh-icosphere.ply
```
