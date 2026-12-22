# The viewport

`Viewport3D` is a Dovy-UI component in the `dovy3dui` package: a mesh in a window, turned, moved and zoomed by the person.

```kotlin dovy
import ui.{state, Modifier}
import dovy3dui.{Viewport3D, OrbitCamera}

let camera = state(OrbitCamera.framing(mesh))
Viewport3D(mesh, camera, label = "Engine block", modifier = Modifier.fill())
```

The camera is a `State<OrbitCamera>` the caller owns, so the program can read where the person looks, set it (a "front view" button is `camera.value = camera.value.copy(yaw = 0, pitch = 0)`), or share it between two viewports. An `OrbitCamera` orbits a `target` at a `distance`, `yaw` radians about the vertical axis and `pitch` radians above the horizon; `orbited`, `panned` and `zoomed` return a moved copy, and `camera()` gives the `dovy3d.Camera` it stands for.

## Input

| Input | Does |
|---|---|
| Drag (mouse, one finger, pen) | Orbit about the target |
| Two-finger pan (touch, trackpad) | Pan the target across the view |
| Pinch, mouse wheel | Zoom towards the target |
| Arrow keys | Orbit by 5° |
| Shift + arrow keys | Pan by a tenth of the view |
| Page Up, Page Down | Zoom in, out |
| Home | Frame the whole mesh again |

The viewport is focusable, so it takes keys once clicked or reached with Tab; a drag that leaves it keeps orbiting until the button is released. It uses three hooks Dovy-UI gained for it, usable by any component: `Modifier.onPointer` (press, move and release, captured until release, in the element's own coordinates), `Modifier.onWheel`, and `Modifier.onKey` (keys of the focused element, before shortcuts), and the `Canvas` component, which draws operations a function returns for its bounds.

## Drawing: GPU when there is one

The options are `dovy3d.RenderOptions` (the size is the element's). How the mesh is drawn depends on the window:

- **On a window a GPU draws** (Vulkan on Linux, Direct3D 12 on Windows, Metal on macOS and iOS, which set `Window.gpuDrawn`), the mesh goes into the display list as polygons: `dovy3d.project` shades each face and sorts the faces from far to near, and the GPU fills them, antialiased, at the display's density. Meshes larger than `maxTriangles` (20,000) are simplified for this first.
- **Elsewhere** (the CPU rasterizer of Dovy-UI, headless tests, a machine with no GPU), Dovy-3D's own rasterizer draws the mesh with a depth buffer and per-pixel shading into a picture, kept until the mesh, the camera, the options or the size change.

`renderer = ViewportRenderer.Cpu` or `ViewportRenderer.Gpu` forces one. The two agree to within a few levels on most pixels; per-pixel shading on the CPU is smoother on curved surfaces, flat faces on the GPU path are faster. The Vulkan test draws the viewport's display list with lavapipe and compares it with Dovy-UI's reference rasterizer.

## Testing a viewport

Dovy-UI's `render` test API drives it like a person: `screen.dispatch(InputEvent.PointerDown(x, y))`, moves and releases orbit it, `InputEvent.Wheel` and `Pinch` zoom, `screen.pressKeys(...)` turns it, and `screen.image()` gives the pixels for `expectGolden`.
