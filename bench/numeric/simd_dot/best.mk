// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// simd-dot in Mk at its best: four vectors of sums.
import std.simd

const Lanes = 8

type V = simd.Vec[f32, Lanes]

Dot(a: []f32, b: []f32): f32 {
    n := a.Len()
    var s0 := V.Zero()
    var s1 := V.Zero()
    var s2 := V.Zero()
    var s3 := V.Zero()
    var i := 0
    for i + 4 * Lanes <= n {
        s0 = s0 + V.FromSlice(a, i) * V.FromSlice(b, i)
        s1 = s1 + V.FromSlice(a, i + Lanes) * V.FromSlice(b, i + Lanes)
        s2 = s2 + V.FromSlice(a, i + 2 * Lanes) * V.FromSlice(b, i + 2 * Lanes)
        s3 = s3 + V.FromSlice(a, i + 3 * Lanes) * V.FromSlice(b, i + 3 * Lanes)
        i += 4 * Lanes
    }
    var lanes := ((s0 + s1) + (s2 + s3)).ToArray()
    for i < n {
        lanes[i % Lanes] += a[i] * b[i]
        i += 1
    }
    var sum: f32 = 0.0
    for x in lanes {
        sum += x
    }
    return sum
}

export Main(sys: &System): OutOfMemory|ParseError|WriteError!void {
    n := if sys.args.Len() > 1 { Cast[int](try sys.args[1].ParseInt()) } else { 1000 }
    a := try sys.arena.Slice[f32](n)
    b := try sys.arena.Slice[f32](n)
    for i in 0..n {
        a[i] = Cast[f32](i % 7) * 0.5
        b[i] = Cast[f32](i % 5) * 0.25
    }
    var total := 0.0
    for _ in 0..200 {
        total += f64(Dot(a[..], b[..]))
    }
    try sys.Print("{total}\n", (total))
}
