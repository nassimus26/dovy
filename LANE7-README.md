# Lane 7: Dovy-UI on types the compiler checks

Branch `lane7-ui`, on top of `lane6-modern-stream-ui` (1f206d3ce). It finishes the rewrite of Dovy-UI that lane 6 began: `ui/core`, the GPU back ends, the shells, the examples and `3d/ui`.

The products of this branch need the compiler of this branch: an older one refuses the `@NoFail` marks of the element tree, and proves less.

## In short

- **`ui/core`: 1705 conditions checked at run time became 301; 926 proved became 3851.**
- **Every read of the element tree is proved.** `arena.column[Int(e)]`, which lane 6 left as a fact about two objects that no condition can state, is gone: an `Element` is a number that every arena has.
- **Six members refuse an unproved condition** (`unproved-condition = "deny"`): `ui/vulkan`, `ui/d3d12`, `ui/metal`, `ui/shell-web`, `ui/examples/tasks`, `3d/ui`. Each function that still checks one says why beside it.
- **No `ui/core` benchmark is more than 3% slower at the median; one row of the GPU benchmark is (a paced dashboard at 1080p, 5% on a frame of 0.3 ms).** Queries are 36% faster, scaled pictures 48%, 3D scenes 14%, painting 9%.
- **The compiler learned six things, in both compilers with equal output**: they are general, and other lanes gain from them.

## The arena: how an element is proved to be in it

Three designs were possible.

| Design | Result |
|---|---|
| A handle that only its arena makes | The compiler still has to relate the number to the length of the arena's lists: a fact about two objects |
| One list of records, instead of 14 lists read by one index | One check a read instead of 14, but the check stays |
| **An arena that has every element there can be** | Proved by the type of the element alone |

The third is what is built. `Element` is `u32 where it < 4194304`. An arena holds a list of 4096 pages (`List<RecordPage> where it.count == 4096`), and a page an `Array<Record, 1024>`. `pages[Int(e) / 1024].at[Int(e) % 1024]` is in range for every `Element`, by the two types. A page is made when the first of its elements is, and one empty page stands for all the others, so an empty arena costs 4096 pointers (32 KiB) and one page.

What it costs: a window holds at most 4,194,303 elements at once, and the one after that fails with its own message. What it gives: no bounds check on any read of the tree, and one record of 56 bytes, so the fields of an element are in one cache line. All the accessors are `@NoFail @NoAlloc @NoSuspend`.

## Conditions, before and after

`dovy check --facts` on each module's own code, tests left out. A type with a condition adds conditions of its own, so the totals grow.

| `ui/core` module | Proved before | Checked before | Proved now | Checked now |
|---|---|---|---|---|
| **all** | 926 | 1705 | 3851 | 301 |
| `render` | 88 | 290 | 308 | 22 |
| `scene` | 137 | 158 | 262 | 10 |
| `layout` | 16 | 156 | 235 | 4 |
| `ttf` | 353 | 112 | 525 | 46 |
| `shape` | 84 | 88 | 160 | 22 |
| `query` | 8 | 85 | 175 | 6 |
| `lazy` | 8 | 81 | 195 | 5 |
| `window` | 4 | 80 | 147 | 24 |
| `arena` | 0 | 75 | 166 | 7 |
| `gpuframe` | 15 | 69 | 143 | 9 |
| `editing` | 20 | 60 | 167 | 17 |
| `focus` | 17 | 52 | 225 | 2 |
| `overlays` | 15 | 38 | 115 | 3 |
| `raster` | 46 | 35 | 107 | 10 |
| `atlas` | 4 | 33 | 56 | 10 |
| `inspector` | 8 | 27 | 62 | 6 |
| `layer` | 9 | 26 | 45 | 10 |
| `datepicker` | 3 | 26 | 50 | 3 |
| `controls` | 2 | 26 | 59 | 3 |
| `components` | 0 | 23 | 40 | 0 |
| `scrollbar` | 0 | 21 | 43 | 3 |
| `typeface` | 7 | 19 | 29 | 12 |
| `input` | 3 | 15 | 54 | 2 |
| `damage` | 28 | 13 | 48 | 5 |
| `router` | 11 | 11 | 15 | 9 |
| `navigation` | 0 | 11 | 10 | 0 |
| `textmodel` | 6 | 10 | 14 | 4 |
| `table` | 2 | 8 | 11 | 6 |
| `animate` | 0 | 8 | 10 | 4 |
| `widgets` | 3 | 6 | 7 | 4 |
| `dragdrop` | 0 | 6 | 20 | 4 |
| `gestures` | 0 | 5 | 19 | 4 |
| `contextmenu` | 3 | 5 | 27 | 0 |
| `audit` | 4 | 5 | 32 | 0 |
| `hotpatch` | 7 | 4 | 7 | 4 |
| `state` | 0 | 4 | 1 | 3 |
| `testing` | 2 | 3 | 23 | 1 |
| `form` | 0 | 3 | 7 | 0 |
| `commands` | 0 | 2 | 0 | 2 |
| `scope` | 6 | 2 | 8 | 2 |
| `theme` | 0 | 2 | 7 | 0 |
| `pacing` | 0 | 1 | 0 | 1 |
| `pointer` | 0 | 1 | 4 | 1 |
| `pixels` | 0 | 0 | 201 | 11 |
| `files` | 3 | 0 | 3 | 0 |
| `reload` | 4 | 0 | 4 | 0 |
| `props` | 0 | 0 | 5 | 0 |

| Member (own code) | Proved before | Checked before | Proved now | Checked now |
|---|---|---|---|---|
| `ui/vulkan` | 18 | 168 | 184 | 31 |
| `ui/d3d12` | 20 | 107 | 204 | 29 |
| `ui/metal` | 17 | 79 | 165 | 10 |
| `ui/shell-linux` | 51 | 124 | 164 | 83 |
| `ui/shell-windows` | 37 | 93 | 94 | 51 |
| `ui/shell-web` | 1 | 38 | 34 | 15 |
| `ui/shell-macos` | 6 | 48 | 17 | 43 |
| `ui/shell-ios` | 5 | 34 | 16 | 29 |
| `ui/shell-android` | 30 | 56 | 54 | 46 |
| `ui/examples/tasks` | 0 | 4 | 8 | 0 |
| `ui/targets` | 12 | 14 | 14 | 14 |
| `ui/bench` | 13 | 22 | 20 | 19 |
| `3d/ui` | 6 | 28 | 28 | 17 |

`ui/shell-windows` is compiled for Windows only. It was read here from a copy whose `@When(os = "windows")` says `linux`; no program of it was run.

**Marks**: 147 functions are `@NoFail`, 226 `@NoAlloc` and 243 `@NoSuspend` (lane 6 left 6 in all). They are on functions the compiler proved, never on the members of a trait or on a generic function, which is only checked where it is used.

## What was rewritten

**`ui/core`**
- `arena`: above. `Slab` too: `put`, `get`, `find`, `replace`, `drop`.
- `pixels` (new): what touches bytes. A run of pixels is asked for with `requires` once a row (`blendRun`, `maskRun`, `mixRun`, `copyRun`), and each byte in it is proved.
- `render`: images on `Pixels`; `ImageSide`, `PixelEdge`; the PNG reader and writer.
- `scene`: matrices, colours and samples are values in place of lists; a mesh's look and lights are read once a mesh, not once a pixel; a row of samples is asked for once.
- `layout`: a grid is a list of columns, of rows and of cells, in place of eight lists read by one index.
- `lazy`: counts of items, lines and columns have types; the anchor moves in a local.
- `shape`: a record a letter and a record a cluster, in place of parallel lists; caret stops are a list that is never empty.
- `editing`: a field's lines are a list that is never empty, the caret is a `CharPlace`, and words and lines have `ensures`.
- `ttf`, `typeface`, `raster`, `atlas`, `gpuframe`, `layer`, `damage`: glyph numbers, font units, texture places and moves have types. A scrolled frame is compared without building two more display lists.
- `window`, `focus`, `overlays`, `controls`, `navigation`, `datepicker`, `textmodel`, `animate`, `query`: `itemAfter` and `itemBefore` in place of `(i + n - 1) % n`, `ClockTime`, scopes found through `scopeKept`, one place that counts a repaint.

**Back ends**: sizes are `ImageSide` and `ByteCount`, a clip has its `width` and `height`, the records of a scene are one list. The number of the frame in flight indexes an `Array` on Direct3D 12.

**Shells**: `pixelSide(length, scale)` in place of ten copies of the same sum; a number Windows gives has the range of its size; the arguments of a Wayland event, hexadecimal digits and UTF-16 counts have types.

**`ui/examples/tasks`** shows it to a reader: `type Priority = Int where it in 0..2`, and no check left.

## API changes

A constant that breaks one of these is now an error when building. A value known only at run time fails where it is given, not later.

| Where | Was | Is |
|---|---|---|
| `Handle.index`, `Query.root`, `GpuFrame.targetAt`, `ScrollRun.element` | `u32` | `Element` |
| The sizes of `Image`, `GlyphAtlas`, `GpuFrame`, `GpuFrame.build`, `GpuImage`, `Target`, `Swapchain`, Metal's `Surface`, `Frame` | `Int` | `ImageSide`, 0 to 1,048,576 |
| `Image.at`, `bgraRows`, `drawing`, `fromRgba`; `GlyphAtlas.at`; the web shell's `frameMessage` | `Int` | `ImageSide` |
| `GpuClip`, `PixelClip`, `Mask`, `Path.mask`, `GlyphQuad`, `GpuShift` | `Int` | `PixelEdge`, `GlyphPlace`, `PixelMove` |
| `GpuBatch.first`, `count`; `pictureAt`; `GpuBuffer.size`, `Gpu.buffer`, `bytesUp`, `bytesDown`; `shifted`, `untracked` | `Int` | `InstanceCount`, `TextureAt`, `ByteCount`, `FrameCount` |
| `ScrollRun.first`, `end`; `LazyRange` | `Int` | `OpPlace`; `ItemCount`, `ItemOrNone` |
| `Font.glyphOf`, `advance`, `leftBearing`, `outline`, `substitute`, `ligature`, `kerning` | `Int` | `GlyphNumber`, `U16`, `I16` |
| `Window.clock` | `Int` | `ClockTime`, within 126 years of its start |
| `utf16Count` | `Int` | `UnitCount` |
| `Gpu.maxTextureSide` (Metal), `Gpu.slot` (Direct3D 12) | `Int` | `TextureSide`, `FrameSlot` |
| New | | `pixelSide`, `GpuClip.width`, `GpuClip.height` |

What a program can see besides:
- A window holds at most 4,194,303 elements, a lazy container 4,294,967,295 items, a grid 1,048,576 columns.
- `Image.fromPng` gives `null` for an image over 1,048,576 pixels a side.
- `bgra()` of pixels whose bytes are not a multiple of 4 leaves out the last ones; it failed before.
- A window that would be over 1,048,576 pixels a side is drawn at that size; it ran out of memory before.
- A grid cell placed outside its columns, a matrix without 16 numbers, a light without three and a line that names no vertex fail with a sentence, where an index failed before.

## Compiler changes, in both compilers

Each has a program in `crates/dovy_cli/tests/facts/`, and `spec/32-facts.md` says it.

| Change | Test |
|---|---|
| What `y * width`, `i % n`, `n / k`, `n & 255` or a shift of two bounded values gives is bounded; the condition of a `var` field, an element or a call is known in the middle of a sum | `ranges` |
| The index of an `Array<T, N>` is proved by its type. The element is then read and written where the array is: a dev build copied the whole array for each read | `arrays` |
| What `if`, `match` and `??` give keeps its condition and its range, as do a `T?` that is not null and the parameter of a lambda | `branches` |
| A `const` is its value in the code of a function, and a list that is one has its count. The specification said so; neither compiler did it. The lint `known-condition` still says nothing of a test whose answer rests on one, which another build may change (32.13): such a body is read a second time without the values of its constants, for its tests alone | `constants`, `warnings/known_condition` |
| The count of what is no variable, and of a `Bytes`, is at least 0; that of an `Array` is known | `counts` |
| A function with `@When` takes and gives types with a condition, and has clauses | `builds` |

The address of an array's element is no longer computed with overflow checks, which made every function that reads one break `@NoFail`.

## Gaps left in the compiler

Written down, not fixed: each is more than a small change.

```kotlin
// 1. A product of two unknowns against a count: only the ranges of a product
//    are known, not that it grows with its parts. `cells[y * w + x]` is checked.
value Grid(cells: List<u8>, w: Side, h: Side) {
    fun at(x: Side, y: Side): u8 {
        require(cells.count == w * h and x < w and y < h, "outside")
        return cells[y * w + x]
    }
}

// 2. A mean lies between the two: the conversion to `u8` is checked.
fun mix(a: u8, b: u8, part: u8): u8 = u8((Int(a) * Int(part) + Int(b) * (255 - Int(part))) / 255)

// 3. The count of a `var` field of a class is no place: `xs[xs.count - 1]` is
//    checked after `if xs.count > 0`. A `let` copy proves it, and costs a
//    reference count; `getOrNull` and `last` cost nothing.
class Kept(var xs: List<Int> = []) { ... }

// 4. What a loop that adds leaves: after `for i in 0..<n { xs.add(i) }`,
//    `xs.count == n` is not known.

// 5. A stated condition reads literals only: `type Side = Int where it in
//    0..SIDE` is refused, though 32.1 says a constant may be a `const`.

// 6. `n as? Port`, for an `Int?`, is refused: only an `Int` is tested so.

// 7. A field of a class is not passed `inout` ("not compiled yet"): what
//    changes a list in a field has to be a `mut fun` of a value it holds.

// 8. A property with an annotation, `@Suppress(...) pub get half: Small`,
//    cannot have a type with a condition. A function can.
```

`@Suppress` is not taken by a `test`, so a member with `unproved-condition = "deny"` needs its tests proved too, or their loops in a function.

## Speed

`ui/core`, by `ui/bench/cpu` (new here), on one CPU, old and new in turns, 15 to 31 runs a metric. The machine is a shared one and its medians move by several percent, so the lower quartile is given too. Negative is faster.

| Metric | What | Median | Lower quartile |
|---|---|---|---|
| layout | A frame of 1300 elements at a new width: layout and drawing | +1.5% | +1.7% |
| rebuild | A state written, the tree built and laid out again | +0.3% | -1.3% |
| paint | The display list of the window | -8.9% | -9.0% |
| hit | The element at a point | -24.0% | -23.2% |
| query | A test's query over the tree | -36.5% | -37.7% |
| inspect | The inspector's snapshot | -18.1% | -20.7% |
| scroll | A lazy list scrolled | +0.3% | -1.1% |
| shape | Shaping and placing lines of Latin and Arabic | -9.5% | -7.1% |
| scene | A 3D scene by the reference rasterizer | -14.4% | -13.0% |
| picture | A picture scaled to 400 by 300 | -47.5% | -47.2% |
| png | A PNG written and read | +1.7% | +0.5% |
| raster | A whole window rasterized | +0.3% | +3.2% |
| damage | A changed box rasterized again | +1.3% | +0.7% |

What a change cost was found and taken back before it was kept: a contract checked at each pixel made scaled pictures 3 times slower, and is now asked once a row, 48% faster than before; a large value copied to each caller made painting 6% slower, and is inlined.

The GPU frame benchmark (`ui/bench`, Vulkan on lavapipe, 8 rounds of old and new in turns, 24 rows): 22 rows are within 3.5% either way, most within 2%. Two stand out, both of frames near 0.3 ms, where the table's last digit is worth 3%: the form paced at 60 Hz is 7% faster at 1080p, the dashboard paced 5% slower at 1080p and the same at 4K. Measured alone with 400 frames a row, the frame of a form being typed in was 5% slower: the shaper took the lock of the shared fonts twice where it had taken it once. That is mended, and it is now 1.5% slower (9 rounds).

## Tests

The owner ended the lane while the last compiler suites were running. What finished is below, then what did not.

Members, tests passed in dev / in release. None failed on the branch.

| Member | Base | Branch |
| --- | --- | --- |
| ui/core | 245 / 245 | 245 / 245 |
| ui/vulkan | 14 / 14 | 14 / 14 |
| ui/d3d12 | 10 / 10 | 10 / 10 |
| ui/metal | 10 / 10 | 10 / 10 |
| ui/examples/tasks | 4 / 4 | 4 / 4 |
| ui/targets (has no tests) | 0 / 0 | 0 / 0 |
| ui/shell-linux (Xvfb) | 28 of 29 / 29 | 29 / 29 |
| 3d | 61 / 61 | 61 / 61 |
| 3d/ui | 17 / 17 | 17 / 17 |

The one failure on the base is the copy and paste through the X clipboard, while the machine was loaded.

These ran on the final code of the members, and **before the last compiler commit** (`34695f085`). That commit changes only which warnings `known-condition` gives. After it, `ui/core`, `3d`, `3d/ui`, `ui/shell-linux`, `ui/vulkan`, `ui/examples/tasks` and `packages/vector` were checked again, not run again.

The compilers:

| Suite | After the last compiler commit's change | Result |
| --- | --- | --- |
| Conformance, dev, all 1105 programs | no | pass, once one program was adjusted (below) |
| Conformance, release, shard 3 of 8 | no | pass |
| Conformance, mixed, shard 5 of 12 | no | pass |
| Conformance, errors, 334 programs | yes | pass |
| `lints`, `facts` (20), `fix` (9), `costs` (4), `selfhost_lower` (4) | yes | pass |
| `dovy_hir`, `incremental` (23) | yes | pass |
| `lsp` (22) | yes | pass |
| `selfhost` | yes | 9 passed, none failed, then stopped |

Both compilers give the same facts, byte for byte, for every program of `tests/facts` and `tests/warnings`, and for `ui/core`, `3d`, `3d/ui`, `ui/shell-linux` and `packages/vector`; and the same output of `check` for the seven projects named above.

Two expected results changed. `errors/type_condition_places.err` now says "its count is 1" where it said "its count is from 0 to 1 or at least 3". `run/type_condition_values.dovy` makes two of its values in a function, so that its `is Full` tests are run and not known beforehand.

A regression of this lane was found late, and mended: `known-condition` had begun to warn of tests whose answer rests on a `const`, which 32.13 leaves alone.

**Not finished, or not run:**

- The rest of `selfhost`, among them `the_dovy_compiler_warns_as_the_rust_compiler_does`, which covers the last compiler commit. Run it before merging: `cargo test --release -p dovy_cli --test selfhost`.
- `selfhost_mir`, `selfhost_fmt`, `selfhost_unit`, `selfhost_lsp`, `ui_previews`, `snapshots` and `size`. The tests of `dovy_mir` did not run.
- The other shards of the release and mixed conformance runs.
- The macOS, iOS, Android and Windows shells, which cannot run here: they were type-checked only.
- `cargo fmt --check` reports line breaks in `check.rs`, `flow/near.rs`, `flow/ranges.rs` (`dovy_hir`) and `lower/array.rs` (`dovy_mir`). `dovy fmt --check` reports 53 files in `ui/core`, 14 in `ui/shell-linux` and 3 in `3d/ui`; it was not compared with the base.

## What is left, and why

- **Counters** (`+= 1` on frames, repaints, bytes, answered calls: about 60 places in all members). Nothing bounds how often they grow. A wrapping addition would hide the check rather than prove it.
- **`ttf` (46), `render` (22), `atlas` (10), `pixels` (11)**: places read from a font file, which is where a font is refused, and the products of gap 1, asked once a row or once a glyph.
- **`shape` (22)**: a cluster names letters and other clusters by their place in a list. It is a fact about two lists.
- **`window` (24)**: counters, and scopes in a `var` list of a class (gap 3).
- **`editing` (17)**: sums of a caret and what a font measures.
- **`shell-linux` (83), `shell-windows` (51), `shell-macos` (43), `shell-android` (46), `shell-ios` (29)**: numbers given to and taken from the system in 32 bits. They are checked at the border, which is where they belong. The macOS, iOS, Android and Windows shells cannot be run here, so only what the compiler checks was changed in them.
- **`ui/core` and those shells are not on `deny`**: they still check conditions that are no counters.
- **`ui/targets`, `ui/bench`**: programs that measure; their sums are of times.
