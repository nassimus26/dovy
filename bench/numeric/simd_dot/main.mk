// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Dot product of f32 with explicit vectors in Mk: eight lanes, a padded
// tail, the lanes added in order, as reference.c does.
import std.simd

type V8 = simd.Vec[f32, 8]

Dot(a: []f32, b: []f32): f32 {
    n := a.Len()
    var acc := V8.Zero()
    var i := 0
    for i + 8 <= n {
        acc = V8.FromSlice(a, i) * V8.FromSlice(b, i) + acc
        i += 8
    }
    if i < n {
        acc = V8.FromSliceOr(a, i, V8.Zero()) * V8.FromSliceOr(b, i, V8.Zero()) + acc
    }
    lanes := acc.ToArray()
    var sum := lanes[0]
    for k in 1..8 {
        sum += lanes[k]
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
