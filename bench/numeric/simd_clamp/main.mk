// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Clamping a list of f32 between two bounds, 200 times over, in Mk with
// std.simd: eight lanes at a time, then the tail.
import std.simd

type V = simd.Vec[f32, 8]

ClampAll(xs: mut []f32, lo: f32, hi: f32) {
    low := V.Splat(lo)
    high := V.Splat(hi)
    n := xs.Len()
    var i := 0
    for i + 8 <= n {
        V.FromSlice(xs[..], i).Max(low).Min(high).CopyTo(xs, i)
        i += 8
    }
    for i < n {
        x := xs[i]
        xs[i] = if x < lo { lo } else { if x > hi { hi } else { x } }
        i += 1
    }
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    xs := try sys.arena.Slice[f32](n)
    for i in 0..n {
        xs[i] = Cast[f32](i % 23) - 11.0
    }
    var total := 0.0
    for k in 0..200 {
        bound := Cast[f32](10 - k % 10)
        ClampAll(xs, -bound, bound)
        total += f64(xs[k % n])
    }
    var sum := 0.0
    for x in xs {
        sum += f64(x)
    }
    try sys.Print("{total}\n{sum}\n", (total, sum))
}
