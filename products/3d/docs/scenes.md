# Scenes

A `Mesh` is one object. A `Scene` places meshes in the world through a tree of nodes, shows one mesh at several places (instancing), and moves its nodes over time with animations, as glTF files do.

```dovy
import dovy3d.*

fun table(): Scene {
    let leg = cube(1).transformed(Mat4.scaling(Vec3(0.1, 1, 0.1)))
    let top = cube(1).transformed(Mat4.scaling(Vec3(2, 0.1, 1)))
    var s = Scene(name = "table").addingMesh(leg).addingMesh(top)
    // Node 0 lifts the whole table; the top and the four legs hang under it.
    s = s.adding(Node(name = "table", transform = Transform(translation = Vec3(0, 1, 0))))
    s = s.adding(Node(name = "top", transform = Transform(translation = Vec3(0, 0.55, 0)), mesh = 1), parent = 0)
    for (x, z) in [(-0.9, -0.4), (0.9, -0.4), (0.9, 0.4), (-0.9, 0.4)] {
        s = s.adding(Node(transform = Transform(translation = Vec3(x, 0, z)), mesh = 0), parent = 0)
    }
    return s
}
```

## Nodes

A `Node` has a transform relative to its parent: a `Transform` (translation, rotation as a quaternion, scale), or a `matrix` that replaces it when given, as glTF allows either. It may show a mesh (an index into the scene's `meshes`) and has children (indices into the scene's `nodes`); `roots` lists the nodes at the top of the tree.

| Call | Gives |
|---|---|
| `Scene.of(mesh)` | a scene of one node showing `mesh` |
| `scene.addingMesh(mesh)`, `scene.adding(node, parent = i)` | the scene with a mesh, or a node under `parent` (a root without one) |
| `scene.validate()` | an error if an index names nothing or a node is its own ancestor |
| `scene.worldMatrices()` | every node's matrix in the world, its parents' applied |
| `scene.instances()` | each mesh shown, once per node showing it, with its world matrix |
| `scene.flattened()` | the whole scene as one mesh in world space, materials kept |
| `scene.bounds()` | the box around every instance |

A mesh shown by several nodes is stored once: the glTF writer writes its vertices once and names it from each node, and `SceneViewport3D` sends it to the GPU once and draws it at each place.

## Animation

An `Animation` holds `Channel`s, each moving one property (`Translation`, `Rotation` or `Scale`) of one node through keys: `times` in seconds and `values`, three numbers a key, or four (a quaternion's x, y, z, w) for rotations. Between keys a channel goes in straight lines (`Linear`, spherical for rotations), holds (`Step`), or follows glTF's Hermite curve (`CubicSpline`, with an in-tangent, the value and an out-tangent per key).

```dovy
let spin = Channel(1, AnimatedProperty.Rotation, [0, 2], [0, 0, 0, 1, 0, 1, 0, 0])
var s = table()
s.animations = [Animation("spin", [spin])]
let posed = s.at(0, 0.5)                  // the scene half a second in
let again = s.at(0, 2.5, looping = true)  // wrapped round the animation's duration
```

`scene.at(index, time)` gives the scene as the animation has it at that moment: the nodes it moves take their new translation, rotation or scale, and the rest stay as they are. Before the first key and after the last, a channel holds its end values.

## Picking

`ScenePicker.of(scene)` builds one bounding volume hierarchy for each mesh; `cast(ray)` gives the nearest `SceneHit`: the node, the mesh, and the hit in world space. `picker.posed(scene.at(0, t))` reuses the hierarchies for the scene in another pose, as long as its meshes are the same.

## Files

`loadScene(path)` reads a glTF or GLB file's default scene: its meshes, its node tree with each node's transform as written, and its animations. Other formats give a scene of one mesh. `saveScene(path, scene)` writes glTF and GLB with the tree, the instances and the animations, and other formats with the scene flattened. `decodeGltfScene`, `decodeGlbScene`, `encodeGltfScene` and `encodeGlbScene` do the same on text and bytes.

`load(path)` still reads a glTF file as one mesh, every instance moved into place. Scenes written by Dovy-3D were read by trimesh with their nodes and instances, and trimesh's scenes by Dovy-3D.

## In a window

`SceneViewport3D(scene, camera)` takes the same parameters as `Viewport3D` (see [the viewport](viewport.md)); `OrbitCamera.framingScene(scene)` frames it and Home frames it again. To play an animation, give the viewport the scene posed at the moment to show, `scene.at(0, seconds, looping = true)`, with the seconds from Dovy-UI's `frameClock(playing)` in a small component of its own, as the [model viewer](../examples/viewer/src/main.dovy) does with its Play switch:

```dovy
@View
fun Player(scene: Scene, playing: Bool, camera: State<OrbitCamera>) {
    let t = frameClock(playing)
    SceneViewport3D(scene.at(0, f64(t.nanos) / 1e9, looping = true), camera, modifier = Modifier.fill())
}
```
